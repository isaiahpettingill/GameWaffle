import assert from 'node:assert/strict';
import {parseScript} from '../src/wafflescript.mjs';
import {formatTextSource,toTextSyntax,toWaffleSyntax} from '../ui/text-syntax.js';
import {normalizeIdentifiers} from '../ui/text-identifiers.js';

const flat=`# Check the current velocity.
proc \`move along\`(\`previous velocity\`: real, \`requested velocity\`: real) {
  set_velocity(math.hypot(\`previous velocity\`, \`requested velocity\`), entity.vy_real)
}
on tick {
  if (entity_boolean.ready and (entity_real.grounded_speed > 12.0 or entity_real.airborne_speed > 21.0)) {
    entity_integer.ticks+=1
    \`move along\`(entity_real.velocity_before_turning, entity_real.velocity_after_turning)
  } else {
    apply_shaders {
      shader("preset:rain", tint: [0, 1, 2])
    }
  }
}
`;
const expected=parseScript(toWaffleSyntax(flat).source);
const formatted=formatTextSource(flat,64);
const legacy=toWaffleSyntax(formatted).source;
assert.deepEqual(parseScript(legacy),expected);
assert.deepEqual(parseScript(toWaffleSyntax(toTextSyntax(legacy)).source),expected);
assert.equal(formatTextSource(formatted,64),formatted);
assert.ok(formatted.split('\n').every(line=>line.length<=64),formatted);
assert.ok(formatted.includes('# Check the current velocity.'));
assert.equal(normalizeIdentifiers(formatted).filter(change=>change.insert==='requested_velocity').length,2);
const authored=`on tick {
  set_velocity(
    18.0, # Keep this comment.
    entity.vy_real
  )
}
`;
assert.deepEqual(parseScript(toWaffleSyntax(authored).source).events.tick,parseScript('on tick\nvelocity(18.0, entity.vy_real)\nend').events.tick);
assert.match(formatTextSource(authored),/# Keep this comment/);
console.log('Multiline code survives formatting, saving, and reopening without changing the AST.');
