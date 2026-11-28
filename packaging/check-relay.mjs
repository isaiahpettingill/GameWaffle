import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { once } from 'node:events';
import { fileURLToPath } from 'node:url';
import { setTimeout as delay } from 'node:timers/promises';
import { test } from 'node:test';
import { pack } from '../src/pack.mjs';
import { readCartridgeCard, unpack } from '../src/cartridge.mjs';
import { createRelay } from '../src/relay.mjs';

const cartridge = shareable => Buffer.from(pack({
  name:'Relay test', shareable, start:'room', rooms:{room:{}}, atlases:{room:{}}, sprites:{}, audio:{},
}));
const sha = (...parts) => {
  const hash = createHash('sha256');
  for (const part of parts) hash.update(part);
  return hash.digest('hex');
};

async function fixture(t) {
  const players = {
    host:{username:'Host', id:'1'},
    guest:{login:'Guest', id:2},
    other:{name:'Other', sub:'3'},
    blocked:{name:'Blocked', sub:'4'},
    unlisted:{name:'Unlisted', sub:'5'},
  };
  const verifiers = new Map();
  const exchanges = new Map([
    ['discord.com','discord'], ['github.com','github'], ['oauth2.googleapis.com','google'],
  ]);
  const profiles = new Map([
    ['discord.com','discord'], ['api.github.com','github'], ['openidconnect.googleapis.com','google'],
  ]);
  const oauth = Object.fromEntries(['discord','github','google'].map(provider =>
    [provider,{clientId:provider, clientSecret:'test-secret'}]));
  const server = createRelay({
    publicUrl:'http://localhost:8787', oauth,
    allow:['discord:1','github:2','google:3','google:4'], deny:['google:4'],
  }, {
    fetchProvider:async (url, request) => {
      const endpoint = new URL(url);
      if (request.method === 'POST') {
        const provider = exchanges.get(endpoint.hostname);
        assert.equal(request.body.get('client_id'), provider);
        assert.equal(request.body.get('client_secret'), 'test-secret');
        assert.equal(request.body.get('grant_type'), 'authorization_code');
        const key = request.body.get('code');
        const challenge = createHash('sha256').update(request.body.get('code_verifier')).digest('base64url');
        assert.equal(challenge, verifiers.get(key));
        return Response.json({access_token:key});
      }
      const key = request.headers.Authorization.slice(7);
      const provider = profiles.get(endpoint.hostname);
      assert.equal(provider, key === 'host' ? 'discord' : key === 'guest' ? 'github' : 'google');
      return Response.json(players[key]);
    },
  });
  t.after(() => { server.closeAllConnections(); server.close(); });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  const addr = 'http://127.0.0.1:' + server.address().port;
  function request(path, {method='GET', auth, json, bytes, headers={}, redirect='error'} = {}) {
    return fetch(addr + path, {
      method, redirect, headers:{
        ...(auth ? {Authorization:'Bearer ' + auth} : {}),
        ...(json ? {'Content-Type':'application/json'} : {}), ...headers,
      }, body:json ? JSON.stringify(json) : bytes,
    });
  }
  async function login(provider, key, allowed = true, redeemInTest = true) {
    const path = '/auth/' + provider;
    const start = await request(path, {redirect:'manual'});
    assert.equal(start.status, 302);
    const oauth = new URL(start.headers.get('Location'));
    assert.equal(oauth.searchParams.get('response_type'), 'code');
    assert.equal(oauth.searchParams.get('code_challenge_method'), 'S256');
    assert.equal(oauth.searchParams.get('redirect_uri'), 'http://localhost:8787' + path + '/callback');
    verifiers.set(key, oauth.searchParams.get('code_challenge'));
    const cookie = start.headers.get('Set-Cookie').split(';')[0];
    const callback = path + '/callback?' + new URLSearchParams({state:oauth.searchParams.get('state'), code:key});
    assert.equal((await request(callback)).status, 400, 'Require the initiating browser cookie');
    const result = await request(callback, {headers:{Cookie:cookie}});
    assert.equal(result.status, allowed ? 200 : 403, await result.clone().text());
    assert.equal((await request(callback, {headers:{Cookie:cookie}})).status, 400, 'Reject replayed state');
    const html = await result.text();
    if (!allowed) {
      assert.match(html, new RegExp('google:' + players[key].sub));
      return;
    }
    const code = html.match(/value="([A-Za-z0-9_-]{32})"/)?.[1];
    assert.ok(code);
    if (!redeemInTest) return code;
    const redeem = () => request('/api/session', {method:'POST', json:{code}});
    const first = await redeem();
    assert.equal(first.status, 200);
    assert.equal((await redeem()).status, 401, 'Reject replayed login codes');
    return (await first.json()).token;
  }
  return {addr, request, login};
}

test('OAuth, cartridge sharing, late join and player frame history', async t => {
  const {request, login} = await fixture(t);
  assert.equal((await request('/api/games')).status, 401);
  const [host, guest, other] = await Promise.all([
    login('discord','host'), login('github','guest'), login('google','other'),
    login('google','blocked',false), login('google','unlisted',false),
  ]);
  const bytes = cartridge(undefined);
  const hash = sha(bytes);
  assert.equal(readCartridgeCard(bytes).shareable, true);
  const create = (body, auth = host) => request('/api/games', {method:'POST',auth,json:body});
  const started = await create({name:'host title',hash,shareable:true,capacity:2});
  assert.equal(started.status, 201);
  const listing = await started.json();
  const game = '/api/games/' + listing.id;
  const getGames = async () => (await request('/api/games',{auth:guest})).json();
  assert.deepEqual(await getGames(), [], 'Hide unfinished uploads');
  const join = (auth, json = {hash}) => request(game + '/join', {method:'POST',auth,json});
  assert.equal((await join(host)).status, 409, 'Require upload before start');
  const upload = (auth, bytes) => request(game + '/cartridge', {method:'PUT',auth,bytes});
  assert.equal((await upload(guest,bytes)).status, 403);
  const corrupt = Buffer.from(bytes);
  corrupt[corrupt.length - 1] ^= 1;
  assert.equal((await upload(host,corrupt)).status, 422);
  assert.equal((await upload(host,bytes)).status, 204);
  assert.equal((await join(guest)).status, 409, 'Wait for the host');
  const hostJoin = await join(host);
  assert.equal(hostJoin.status, 200);
  const hostSeat = await hostJoin.json();
  assert.equal(hostSeat.slot, 0);
  assert.equal((await getGames())[0].name, 'Relay test', 'Use the title from the signed cartridge');
  assert.equal((await request(game + '/cartridge')).status, 401);
  const download = await request(game + '/cartridge', {auth:guest});
  assert.deepEqual(Buffer.from(await download.arrayBuffer()), bytes);

  const frames = (auth, seat, cursor, held, pressed = 0) =>
    request(game + '/frames',{method:'POST',auth,json:{key:seat.key,cursor,held,pressed,sequence:seat.sequence = (seat.sequence ?? 0) + 1}});
  assert.equal((await frames(host,hostSeat,0,0,16)).status, 200);
  await delay(65);
  assert.equal((await request(game + '/frames', {method:'POST',auth:host,
    json:{key:hostSeat.key,cursor:0,sequence:hostSeat.sequence,held:0,pressed:16}})).status, 200);
  const guestJoin = await join(guest);
  assert.equal(guestJoin.status, 200);
  const guestSeat = await guestJoin.json();
  assert.equal(guestSeat.seed, hostSeat.seed);
  assert.equal(guestSeat.slot, 1);
  assert.equal((await join(other)).status, 409, 'Respect player capacity');
  assert.equal((await frames(guest,hostSeat,0,255)).status, 403);
  assert.equal((await frames(guest,guestSeat,0,8)).status, 200);
  await delay(65);
  const response = await frames(host,hostSeat,0,0);
  const trace = Buffer.from(await response.arrayBuffer());
  const guestTrace = Buffer.from(await (await frames(guest,guestSeat,0,8)).arrayBuffer());
  assert.deepEqual(guestTrace.subarray(0,trace.length), trace, 'Late join gets the same history');
  assert.ok(trace[0] === 1);
  assert.equal(Array.from({length:trace.length / 5}, (_, i) => trace[i * 5 + 1]).filter(buttons => buttons === 16).length,
    1, 'A short press survives polling and a request retry does not repeat it');
  assert.ok(Array.from({length:trace.length / 5}, (_, i) => [trace[i * 5], trace[i * 5 + 2]])
    .some(([roster, input]) => roster === 3 && input === 8));
  const leave = (auth, seat) => request(game + '/leave',{method:'POST',auth,json:{key:seat.key}});
  assert.equal((await leave(guest, guestSeat)).status, 204);
  assert.equal((await join(other)).status, 200, 'Reuse freed guest seat');
  assert.equal((await leave(host, hostSeat)).status, 204);
  assert.deepEqual(await getGames(), []);
  assert.equal((await request(game + '/cartridge',{auth:guest})).status, 404);
});

test('private cartridges require a matching local copy and cannot be uploaded', async t => {
  const {request, login} = await fixture(t);
  const [host, guest] = await Promise.all([login('discord','host'),login('github','guest')]);
  const bytes = cartridge(false);
  assert.equal(unpack(bytes).shareable, false);
  const hash = sha(bytes);
  async function create(shareable, hashValue = hash) {
    const response = await request('/api/games',{method:'POST',auth:host,json:{name:'Game',hash:hashValue,shareable}});
    assert.equal(response.status, 201);
    const {id, nonce} = await response.json();
    return {path:'/api/games/' + id, nonce};
  }
  const forged = Buffer.from(cartridge(true));
  forged[forged.length-1] ^= 1;
  const invalid = await create(true,sha(forged));
  assert.equal((await request(invalid.path + '/cartridge',{method:'PUT',auth:host,bytes:forged})).status, 422);
  const masquerade = await create(true);
  assert.equal((await request(masquerade.path + '/cartridge',{method:'PUT',auth:host,bytes})).status, 403);
  const {path, nonce} = await create(false);
  assert.equal((await request(path + '/cartridge',{method:'PUT',auth:host,bytes})).status, 403);
  const proof = sha(nonce, bytes);
  const join = (auth, json) => request(path + '/join',{method:'POST',auth,json});
  assert.equal((await join(host,{hash,proof})).status, 200);
  assert.equal((await request(path + '/cartridge',{auth:guest})).status, 404);
  assert.equal((await join(guest,{hash:'0'.repeat(64),proof})).status, 409);
  assert.equal((await join(guest,{hash})).status, 409, 'A public hash alone cannot occupy a private seat');
  assert.equal((await join(guest,{hash,proof:sha(nonce,cartridge(true))})).status, 409);
  assert.equal((await join(guest,{hash,proof})).status, 200);
});

test('native host and late guest replay identical simulation frames', {
  skip:!process.env.GAMEWAFFLE_RELAY_NATIVE,
}, async t => {
  const {addr, login} = await fixture(t);
  const [host, guest] = await Promise.all([
    login('discord','host',true,false), login('github','guest',true,false),
  ]);
  const child = spawn(process.env.GAMEWAFFLE_RELAY_NATIVE, [
    'relay::tests::plays_hosted_game', '--exact', '--ignored', '--nocapture',
  ], {
    stdio:'inherit',
    env:{...process.env, RELAY_TEST_ADDRESS:addr, RELAY_TEST_HOST:host, RELAY_TEST_GUEST:guest,
      RELAY_TEST_CARTRIDGE:fileURLToPath(new URL('../web-built/demo.waffle', import.meta.url))},
  });
  const [code] = await once(child,'exit');
  assert.equal(code,0);
});
