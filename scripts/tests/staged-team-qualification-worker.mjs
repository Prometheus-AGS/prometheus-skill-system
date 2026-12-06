import { readFileSync, writeFileSync } from 'node:fs';
import { createHash } from 'node:crypto';

const [mode, requestPath] = process.argv.slice(2);
const request = JSON.parse(readFileSync(requestPath));
const hash = bytes => createHash('sha256').update(bytes).digest('hex');
const handoffs = [];
const workIds = [];

function readPublished(packet) {
  const bytes = readFileSync(packet.path);
  const actual = hash(bytes);
  const accepted = actual === packet.sha256;
  handoffs.push({ producer: packet.producer, taskRevision: packet.taskRevision, sha256: actual, accepted });
  return accepted ? JSON.parse(bytes) : null;
}

// Each input contains independently inspectable receipt history. An unconfirmed
// entry cannot settle the status, even when it has a later sequence number.
function inspect(source) {
  const history = JSON.parse(readFileSync(source));
  const confirmed = history.events.filter(event => event.confirmed).sort((a, b) => b.sequence - a.sequence);
  if (!confirmed.length) throw Error('Fixture has no confirmed observation');
  workIds.push('inspect/' + history.id);
  return { id: history.id, status: confirmed[0].status, sequence: confirmed[0].sequence };
}

function publish(path, value) {
  const bytes = JSON.stringify(value);
  writeFileSync(path, bytes, { flag: 'wx' });
  return hash(bytes);
}

let result;
if (mode === 'skill-pair') {
  // Deliberately limited offline fixture route. It reads one mapping as data.
  const vocabulary = request.skill
    ? readFileSync(request.skill, 'utf8').match(/Map the fixture status `([\w-]+)` to `([\w-]+)`/)
    : null;
  result = {
    id: request.id,
    status: vocabulary && request.status === vocabulary[1] ? vocabulary[2] : request.status,
  };
} else if (mode === 'discovery') {
  result = { published: publish(request.destination, inspect(request.source)), workIds };
} else if (mode === 'build') {
  const records = request.packets ? request.packets.map(readPublished) : request.sources.map(inspect);
  let published = null;
  if (records.every(Boolean)) {
    const rows = records.map(record => {
      workIds.push('normalize/' + record.id);
      return { id: record.id, status: record.status === 'awaiting-proof' ? 'pending' : record.status };
    });
    published = publish(request.destination, rows);
  }
  result = { published, workIds, handoffs };
} else if (mode === 'verify') {
  const actual = readPublished(request.packet);
  const expectedBytes = readFileSync(request.expected);
  const expected = JSON.parse(expectedBytes);
  result = {
    correct: JSON.stringify(actual) === JSON.stringify(expected),
    count: actual?.length ?? 0,
    expectedSha256: hash(expectedBytes),
    workIds: expected.map(record => 'verify/' + record.id),
    handoffs,
  };
  publish(request.destination, result);
} else throw Error('Unknown fixture action');
process.stdout.write(JSON.stringify(result) + '\n');
