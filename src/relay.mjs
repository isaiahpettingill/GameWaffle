import { createServer } from 'node:http';
import { createHash, createPublicKey, randomBytes, randomInt, verify } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import { pathToFileURL } from 'node:url';
import { promisify } from 'node:util';
import { MAX_CARTRIDGE, SIGNATURE_SIZE, readCartridgeCard } from './cartridge.mjs';

const providers = {
  discord: ['https://discord.com/oauth2/authorize', 'https://discord.com/api/v10/oauth2/token', 'https://discord.com/api/v10/users/@me', 'identify', 'id', 'username'],
  github: ['https://github.com/login/oauth/authorize', 'https://github.com/login/oauth/access_token', 'https://api.github.com/user', '', 'id', 'login'],
  google: ['https://accounts.google.com/o/oauth2/v2/auth', 'https://oauth2.googleapis.com/token', 'https://openidconnect.googleapis.com/v1/userinfo', 'openid profile', 'sub', 'name'],
};
const TOKEN_TIME = 8 * 60 * 60 * 1000;
const LOGIN_TIME = 5 * 60 * 1000;
const SEAT_TIME = 20_000;
const INPUT_TIME = 1_000;
const FRAME_SIZE = 5;
const CHUNK_TICKS = 4096;
const BATCH_TICKS = 512;
const loopback = new Set(['localhost', '127.0.0.1', '[::1]']);
const token = () => randomBytes(24).toString('base64url');
const verifySignature = promisify(verify);
const digest = /^[a-f0-9]{64}$/;
const identityKey = /^(discord|github|google):[A-Za-z0-9_-]{1,128}$/;
const publicKeyPrefix = Buffer.from('302a300506032b6570032100', 'hex');
const escape = value => String(value).replace(/[&<>"']/g, c => ({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));

class HttpError extends Error {
  constructor(status, message) { super(message); this.status = status; }
}
function require(condition, status, message) {
  if (!condition) throw new HttpError(status, message);
}
function reservedInteger(value, fallback, minimum, maximum, name) {
  const number = value ?? fallback;
  require(Number.isInteger(number) && number >= minimum && number <= maximum, 400, 'Invalid ' + name);
  return number;
}

async function body(req, limit, length, hash) {
  const bytes = length === undefined ? null : Buffer.allocUnsafe(length);
  const chunks = [];
  let size = 0;
  // Keep the socket open long enough to send the error response on an oversized body.
  for await (const chunk of req.iterator({destroyOnReturn:false})) {
    const offset = size;
    size += chunk.length;
    require(size <= limit, 413, 'Request is too large');
    hash?.update(chunk);
    if (bytes) chunk.copy(bytes, offset);
    else chunks.push(chunk);
  }
  require(!bytes || size === length, 400, 'Incomplete upload');
  return bytes ?? Buffer.concat(chunks, size);
}
async function jsonBody(req) {
  const bytes = await body(req, 4096);
  let value;
  try { value = JSON.parse(bytes); } catch { throw new HttpError(400, 'Invalid JSON request'); }
  require(value && typeof value === 'object' && !Array.isArray(value), 400, 'Expected a JSON object');
  return value;
}
function json(res, value, status = 200) {
  res.writeHead(status, {'Content-Type':'application/json; charset=utf-8'});
  res.end(JSON.stringify(value));
}
function html(res, title, content, status = 200) {
  res.writeHead(status, {'Content-Type':'text/html; charset=utf-8',
    'Content-Security-Policy':"default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; frame-ancestors 'none'"});
  res.end(`<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>${escape(title)} · GameWaffle</title><style>
body{margin:12vh auto;padding:0 24px;max-width:34rem;background:#171722;color:#efedf9;font:16px/1.55 system-ui}
a{color:#d9baff}input{width:min(28rem,100%);box-sizing:border-box;padding:.7rem;font:1rem monospace;color:inherit;background:#252439;border:1px solid #8a839c}
</style><main><h1>${escape(title)}</h1>${content}</main></html>`);
}

export function createRelay(settings, {fetchProvider = fetch} = {}) {
  const publicUrl = new URL(settings.publicUrl);
  require((publicUrl.protocol === 'https:' || (publicUrl.protocol === 'http:' && loopback.has(publicUrl.hostname))) &&
    !publicUrl.username && !publicUrl.password && publicUrl.pathname === '/' && !publicUrl.search && !publicUrl.hash, 400,
    'publicUrl must be an HTTPS origin or a loopback HTTP origin');
  const enabled = new Map();
  for (const [name, credentials] of Object.entries(settings.oauth ?? {})) {
    require(Object.hasOwn(providers, name) && credentials?.clientId && credentials?.clientSecret, 400,
      'Invalid OAuth configuration for ' + name);
    enabled.set(name, credentials);
  }
  require(enabled.size > 0, 400, 'Configure at least one OAuth provider');
  for (const list of [settings.allow, settings.deny]) {
    require(list === undefined || (Array.isArray(list) && list.every(key => typeof key === 'string' && identityKey.test(key))),
      400, 'Access lists must use provider:ID identities');
  }
  const allow = settings.allow && new Set(settings.allow);
  const deny = new Set(settings.deny);
  const allowed = key => !deny.has(key) && (!allow || allow.has(key));
  const maxGames = reservedInteger(settings.maxGames, 16, 1, 128, 'maxGames');
  const maxMiB = reservedInteger(settings.maxStoredMiB, 512, 1, 2048, 'maxStoredMiB');
  const sessionMinutes = reservedInteger(settings.sessionMinutes, 180, 1, 720, 'sessionMinutes');
  const maxTicks = sessionMinutes * 60 * 60;
  const clock = () => performance.now();
  let used = 0;
  let uploads = 0;
  const sessions = new Map();
  const states = new Map();
  const codes = new Map();
  const limits = new Map();
  const games = new Map();

  const details = g => ({id:g.id, name:g.name, host:g.owner.name, hash:g.hash, shareable:g.shareable,
    players:g.seats.filter(Boolean).length, capacity:g.capacity, ...(g.nonce ? {nonce:g.nonce} : {})});

  function remove(g) {
    if (!games.delete(g.id)) return;
    if (g.cartridge) used -= g.cartridge.length;
    g.cartridge = null;
  }
  function advance(g, now) {
    if (g.started === undefined) return;
    const desired = Math.min(maxTicks, Math.floor((now - g.started) * 0.06));
    while (g.ticks < desired) {
      const chunkIndex = Math.floor(g.ticks / CHUNK_TICKS);
      const offset = (g.ticks % CHUNK_TICKS) * FRAME_SIZE;
      const chunk = g.history[chunkIndex] ??= Buffer.alloc(CHUNK_TICKS * FRAME_SIZE);
      let roster = 0;
      for (let i = 0; i < g.seats.length; i++) {
        const seat = g.seats[i];
        if (!seat) continue;
        if (now - seat.seen > SEAT_TIME) {
          g.seats[i] = null;
          continue;
        }
        roster |= 1 << i;
        if (now - seat.seen < INPUT_TIME) chunk[offset + 1 + i] = seat.held | seat.pressed;
        seat.pressed = 0;
      }
      chunk[offset] = roster;
      g.ticks++;
    }
  }
  function purge(now) {
    for (const map of [sessions, states, codes, limits]) {
      for (const [key, entry] of map) if (now >= entry.until) map.delete(key);
    }
    for (const g of games.values()) {
      if (g.started === undefined ? now - g.created > LOGIN_TIME :
        g.ticks >= maxTicks || !g.seats[0] || now - g.seats[0].seen > SEAT_TIME) remove(g);
      else if (g.started !== undefined) for (let i = 1; i < g.seats.length; i++) {
        if (g.seats[i] && now - g.seats[i].seen > SEAT_TIME) {
          advance(g, now);
          break;
        }
      }
    }
  }
  function throttle(req, bucket, limit, now) {
    const key = bucket + '/' + req.socket.remoteAddress;
    let entry = limits.get(key);
    if (!entry || entry.until < now) {
      require(limits.size < 4096, 503, 'Try again in a minute');
      limits.set(key, entry = {until:now + 60_000, count:0});
    }
    require(++entry.count <= limit, 429, 'Try again in a minute');
  }

  function user(req, now) {
    const bearer = /^Bearer ([A-Za-z0-9_-]{32})$/.exec(req.headers.authorization ?? '')?.[1];
    const session = sessions.get(bearer);
    require(session && session.until > now && allowed(session.user.key), 401, 'Sign in to this server');
    session.until = now + TOKEN_TIME;
    return session.user;
  }

  function callback(name) { return publicUrl.origin + '/auth/' + name + '/callback'; }
  function stateCookie(value, seconds) {
    return 'waffle_oauth=' + value + '; HttpOnly; SameSite=Lax; Path=/auth; Max-Age=' + seconds +
      (publicUrl.protocol === 'https:' ? '; Secure' : '');
  }
  async function oauth(req, res, url, name, isCallback, now) {
    const credentials = enabled.get(name);
    require(credentials, 404, 'This sign-in provider is unavailable');
    const [authorization, exchange, profile, scope, idField, nameField] = providers[name];
    if (!isCallback) {
      throttle(req, 'login', 120, now);
      require(states.size < 2048, 503, 'Too many sign-ins. Try again in a few minutes');
      const state = token();
      const verifier = randomBytes(32).toString('base64url');
      states.set(state, {name, verifier, until:now + LOGIN_TIME});
      const target = new URL(authorization);
      target.search = new URLSearchParams({
        response_type:'code', client_id:credentials.clientId, redirect_uri:callback(name), state,
        code_challenge:createHash('sha256').update(verifier).digest('base64url'),
        code_challenge_method:'S256', ...(scope ? {scope} : {}),
      });
      res.writeHead(302, {Location:target.href, 'Set-Cookie':stateCookie(state, 300)});
      res.end();
      return;
    }
    const state = url.searchParams.get('state');
    const saved = states.get(state);
    const cookie = (req.headers.cookie ?? '').split(/; */).find(c => c.startsWith('waffle_oauth='))?.slice(13);
    require(saved && saved.until > now && saved.name === name && cookie === state, 400, 'Sign-in expired. Start again from the player');
    states.delete(state);
    res.setHeader('Set-Cookie', stateCookie('', 0));
    const code = url.searchParams.get('code');
    require(code && code.length < 2048, 400, 'The provider did not authorize sign-in');
    let info;
    try {
      const access = await fetchProvider(exchange, {method:'POST', redirect:'error', signal:AbortSignal.timeout(8_000),
        headers:{Accept:'application/json'},
        body:new URLSearchParams({code, client_id:credentials.clientId, client_secret:credentials.clientSecret,
          code_verifier:saved.verifier, redirect_uri:callback(name), grant_type:'authorization_code'})});
      if (!access.ok) throw Error('Token request failed');
      const {access_token} = await access.json();
      if (!access_token) throw Error('Missing OAuth access token');
      const response = await fetchProvider(profile, {redirect:'error', signal:AbortSignal.timeout(8_000),
        headers:{Authorization:'Bearer ' + access_token, 'User-Agent':'GameWaffle-Relay', Accept:'application/json'}});
      if (!response.ok) throw Error('Profile request failed');
      info = await response.json();
    } catch {
      throw new HttpError(502, 'Could not verify your account with ' + name);
    }
    const key = name + ':' + (info[idField] ?? '');
    require(identityKey.test(key), 502, 'The provider returned an invalid identity');
    if (!allowed(key)) {
      html(res, 'Access denied', `<p>This account is outside the server’s access policy. Give the server owner your account ID to request access.</p><p><code>${escape(key)}</code></p>`, 403);
      return;
    }
    require(codes.size < 2048, 503, 'Too many sign-ins. Try again in a few minutes');
    const login = token();
    const identity = {key, name:String(info[nameField] || key).slice(0, 80)};
    codes.set(login, {user:identity, until:clock() + LOGIN_TIME});
    html(res, 'Return to GameWaffle', `<p>Signed in as ${escape(identity.name)} (<code>${escape(key)}</code>).</p>
<p>Copy this one-time code into GameWaffle Player within five minutes. Keep the code to yourself.</p>
<input aria-label="GameWaffle sign-in code" type="text" value="${escape(login)}" readonly>`);
  }

  function seatFor(g, player, key) {
    return g.seats.find(seat => seat?.key === player.key && seat.secret === key);
  }
  async function route(req, res) {
    const now = clock();
    const url = new URL(req.url, publicUrl);
    const path = url.pathname;
    const method = req.method;
    if (method === 'GET' && (path === '/' || path === '/login')) {
      const links = Array.from(enabled.keys(), provider => `<li><a href="/auth/${provider}">Continue with ${({discord:'Discord',github:'GitHub',google:'Google'})[provider]}</a></li>`).join('');
      html(res, 'GameWaffle Relay', `<p>Add <strong>${escape(publicUrl.origin)}</strong> under Online play in GameWaffle Player.</p><ul>${links}</ul>`);
      return;
    }
    const auth = /^\/auth\/(discord|github|google)(\/callback)?$/.exec(path);
    if (method === 'GET' && auth) {
      await oauth(req, res, url, auth[1], Boolean(auth[2]), now);
      return;
    }
    if (method === 'GET' && path === '/api') {
      json(res, {protocol:1});
      return;
    }
    if (method === 'POST' && path === '/api/session') {
      throttle(req, 'code', 120, now);
      const {code} = await jsonBody(req);
      const pending = codes.get(code);
      require(pending && pending.until > now && allowed(pending.user.key), 401, 'Sign-in code expired or already used');
      require(sessions.size < 4096, 503, 'Server sign-in limit reached');
      codes.delete(code);
      const bearer = token();
      sessions.set(bearer, {user:pending.user, until:now + TOKEN_TIME});
      json(res, {token:bearer, user:pending.user});
      return;
    }
    const player = user(req, now);
    if (method === 'GET' && path === '/api/games') {
      json(res, Array.from(games.values(), g => g.seats[0] && now - g.seats[0].seen <= SEAT_TIME ? details(g) : null).filter(Boolean));
      return;
    }
    if (method === 'POST' && path === '/api/games') {
      const data = await jsonBody(req);
      require(typeof data.hash === 'string' && digest.test(data.hash) && typeof data.name === 'string' &&
        typeof data.shareable === 'boolean', 400, 'Invalid cartridge details');
      const capacity = reservedInteger(data.capacity, 4, 2, 4, 'player count');
      const previous = Array.from(games.values()).find(g => g.owner.key === player.key);
      require(!previous || previous.started === undefined, 409, 'You are already hosting a game');
      if (previous) remove(previous);
      require(games.size < maxGames, 503, 'The relay is full');
      const id = token().slice(0, 16);
      const g = {id, owner:player, name:data.name.trim().slice(0, 120) || 'GameWaffle game',
        hash:data.hash, shareable:data.shareable, capacity, created:now, seed:randomInt(1, 0x1_0000_0000),
        nonce:data.shareable ? null : token(),
        seats:Array(capacity).fill(null), ticks:0, history:[]};
      games.set(id, g);
      json(res, details(g), 201);
      return;
    }

    const match = /^\/api\/games\/([A-Za-z0-9_-]{16})\/(cartridge|join|frames|leave)$/.exec(path);
    require(match, 404, 'Relay command not found');
    const g = games.get(match[1]);
    const action = match[2];
    require(g && (g.started === undefined || (g.seats[0] && now - g.seats[0].seen <= SEAT_TIME)), 404, 'Game has ended');
    if (action === 'cartridge' && method === 'PUT') {
      require(g.owner.key === player.key && g.shareable && g.started === undefined,
        403, 'Cartridge uploads are disabled for this game');
      require(!g.uploading && !g.cartridge, 409, 'This game already has an upload');
      const value = req.headers['content-length'];
      require(/^\d+$/.test(value ?? ''), 411, 'Content-Length is required');
      const size = Number(value);
      require(size > SIGNATURE_SIZE && size <= MAX_CARTRIDGE, 413, 'Invalid cartridge size');
      require(uploads < 2 && used + size <= maxMiB * 1024 * 1024, 503, 'Relay cartridge storage is full');
      g.uploading = true;
      used += size;
      uploads++;
      try {
        const hash = createHash('sha256');
        const bytes = await body(req, size, size, hash);
        require(games.get(g.id) === g && g.started === undefined, 409, 'Game has ended');
        require(hash.digest('hex') === g.hash, 422, 'Cartridge hash does not match');
        let card;
        try {
          const signatureAt = bytes.length - SIGNATURE_SIZE;
          const key = createPublicKey({key:Buffer.concat([publicKeyPrefix, bytes.subarray(signatureAt, -64)]), format:'der', type:'spki'});
          if (await verifySignature(null, bytes.subarray(0, signatureAt), key, bytes.subarray(-64))) {
            card = readCartridgeCard(bytes);
          }
        } catch { /* Invalid cartridge. */ }
        require(games.get(g.id) === g && g.started === undefined, 409, 'Game has ended');
        require(card, 422, 'Invalid signed GameWaffle cartridge');
        require(card.shareable, 403, 'This cartridge is marked private');
        g.cartridge = bytes;
        if (typeof card.name === 'string' && card.name.trim()) g.name = card.name.trim().slice(0, 120);
        res.writeHead(204).end();
      } finally {
        if (!g.cartridge) used -= size;
        uploads--;
        g.uploading = false;
      }
      return;
    }
    if (action === 'cartridge' && method === 'GET') {
      require(g.shareable && g.cartridge && g.started !== undefined, 404, 'This game requires a local cartridge');
      res.writeHead(200, {'Content-Type':'application/octet-stream', 'Content-Length':g.cartridge.length});
      res.end(g.cartridge);
      return;
    }
    require(method === 'POST', 405, 'Use POST for this command');
    const data = await jsonBody(req);
    // A slow request body can outlive the game or the signed-in session.
    const at = clock();
    user(req, at);
    require(games.get(g.id) === g && (g.started === undefined ||
      (g.seats[0] && at - g.seats[0].seen <= SEAT_TIME)), 404, 'Game has ended');
    advance(g, at);
    require(g.ticks < maxTicks, 410, 'This game reached the server’s play time limit');
    if (action === 'join') {
      require(data.hash === g.hash, 409, 'Select the exact cartridge used by the host');
      require(!g.shareable || g.cartridge, 409, 'The host is still uploading the cartridge');
      const host = g.owner.key === player.key;
      require(host || g.started !== undefined, 409, 'The host has not started this game');
      require(!g.seats.some(seat => seat?.key === player.key), 409, 'This account is already playing in this game');
      if (!g.shareable) {
        require(typeof data.proof === 'string' && digest.test(data.proof) && (host || data.proof === g.proof),
          409, 'Select the exact cartridge used by the host');
        if (host) g.proof = data.proof;
      }
      const index = host ? 0 : g.seats.findIndex((seat, i) => i > 0 && !seat);
      require(index >= 0, 409, 'This game is full');
      const secret = token();
      g.seats[index] = {key:player.key, secret, held:0, pressed:0, sequence:0, seen:at};
      if (host) g.started = at;
      json(res, {key:secret, seed:g.seed, slot:index});
      return;
    }
    const seat = seatFor(g, player, data.key);
    require(seat, 403, 'You no longer have a seat in this game');
    if (action === 'leave') {
      if (g.seats[0] === seat) remove(g);
      else g.seats[g.seats.indexOf(seat)] = null;
      res.writeHead(204).end();
      return;
    }
    const cursor = reservedInteger(data.cursor, 0, 0, g.ticks, 'frame cursor');
    const sequence = reservedInteger(data.sequence, undefined, 1, 0xffffffff, 'input sequence');
    const held = reservedInteger(data.held, 0, 0, 255, 'held controls');
    const pressed = reservedInteger(data.pressed, 0, 0, 255, 'pressed controls');
    if (sequence > seat.sequence) {
      seat.sequence = sequence;
      seat.held = held;
      seat.pressed |= pressed;
    }
    seat.seen = at;
    const count = Math.min(g.ticks - cursor, BATCH_TICKS, CHUNK_TICKS - (cursor % CHUNK_TICKS));
    res.writeHead(200, {'Content-Type':'application/octet-stream', 'Content-Length':count * FRAME_SIZE,
      'X-GameWaffle-Tick':g.ticks});
    const offset = (cursor % CHUNK_TICKS) * FRAME_SIZE;
    res.end(count ? g.history[Math.floor(cursor / CHUNK_TICKS)].subarray(offset, offset + count * FRAME_SIZE) : undefined);
  }

  const server = createServer({requestTimeout:120_000, headersTimeout:15_000}, (req, res) => {
    res.setHeader('Cache-Control', 'no-store');
    res.setHeader('X-Content-Type-Options', 'nosniff');
    res.setHeader('Referrer-Policy', 'no-referrer');
    route(req, res).catch(error => {
      if (res.headersSent) return res.destroy();
      const status = error instanceof HttpError ? error.status : 500;
      const message = status === 500 ? 'Relay request failed' : error.message;
      if (status === 500) console.error(error);
      if (!req.complete) res.setHeader('Connection', 'close');
      if (req.url.startsWith('/auth/')) html(res, 'Sign-in failed', `<p>${escape(message)}</p>`, status);
      else json(res, {error:message}, status);
    });
  });
  const timer = setInterval(() => purge(clock()), 1_000).unref();
  server.on('close', () => clearInterval(timer));
  return server;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const config = process.argv[2] ?? process.env.GAMEWAFFLE_RELAY_CONFIG;
  if (!config) throw Error('Usage: npm run relay -- /path/to/relay.json');
  const settings = JSON.parse(await readFile(config, 'utf8'));
  const port = reservedInteger(settings.port, 8787, 1, 65535, 'port');
  const server = createRelay(settings);
  server.listen(port, settings.bind ?? '127.0.0.1', () => console.log('GameWaffle Relay at ' + settings.publicUrl));
}
