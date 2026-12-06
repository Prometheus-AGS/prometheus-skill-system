import { readFileSync, writeFileSync } from 'node:fs';

const [mode, requestPath] = process.argv.slice(2);
const request = JSON.parse(readFileSync(requestPath));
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
  result = JSON.parse(readFileSync(request.source));
  writeFileSync(request.destination, JSON.stringify(result), { flag: 'wx' });
} else if (mode === 'build') {
  const records = request.inputs.map(path => JSON.parse(readFileSync(path)));
  result = records.map(record => ({
    id: record.id,
    status: record.status === 'awaiting-proof' ? 'pending' : record.status,
  }));
  writeFileSync(request.destination, JSON.stringify(result), { flag: 'wx' });
} else if (mode === 'verify') {
  const actual = JSON.parse(readFileSync(request.actual));
  const expected = JSON.parse(readFileSync(request.expected));
  result = { correct: JSON.stringify(actual) === JSON.stringify(expected), count: actual.length };
} else throw Error('Unknown fixture action');
process.stdout.write(JSON.stringify(result) + '\n');
