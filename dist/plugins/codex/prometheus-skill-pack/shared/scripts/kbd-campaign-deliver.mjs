#!/usr/bin/env node
// Deliver a versioned campaign to operator-provisioned Maildirs on this host.
// The signer runs independently. This process receives only the signed grant.
import fs from 'node:fs';
import path from 'node:path';
import {parseArgs} from 'node:util';
import {randomUUID} from 'node:crypto';
import {ownerDecision, readApproval, verifyApproval, withDecisionLock} from './lib/kbd-owner-decision.mjs';
import {sha256, stableJson, isSafeId} from './lib/kbd-worklist.mjs';
import {decideExecution, executionMode, recordExecutionDecision} from './lib/vlbv-execution-gate.mjs';

function required(args, key) {
  if (!args[key]) throw new Error('Missing --' + key);
  return args[key];
}

function integer(value, name) {
  if (!/^(0|[1-9][0-9]*)$/.test(String(value)) || !Number.isSafeInteger(Number(value))) {
    throw new Error(name + ' must be a nonnegative safe integer in minor currency units');
  }
  return Number(value);
}

function directory(dir) {
  const resolved = fs.realpathSync(dir);
  if (path.resolve(dir) !== resolved || !fs.statSync(resolved).isDirectory()) {
    throw new Error('Invalid provisioned delivery directory: ' + dir);
  }
  return resolved;
}

function approvedAudience(file) {
  const recipients = fs.readFileSync(file, 'utf8').split(/\r?\n/).filter(Boolean);
  if (!recipients.length || recipients.some(id => !/^[a-z0-9][a-z0-9._-]{0,63}$/.test(id))
      || new Set(recipients).size !== recipients.length) {
    throw new Error('The audience must contain unique local mailbox IDs, one per line');
  }
  return recipients.sort();
}

function inputs(args, ceiling) {
  const project = fs.realpathSync(required(args, 'project'));
  const campaign = required(args, 'campaign');
  const audience = required(args, 'audience');
  const phase = required(args, 'phase');
  if (![campaign,audience,phase].every(isSafeId)) throw new Error('Invalid campaign, audience or phase ID');
  const root = directory(fs.realpathSync(required(args, 'delivery-root')));
  const recipients = approvedAudience(required(args, 'recipients'));
  const body = fs.readFileSync(required(args, 'message'));
  if (!body.length) throw new Error('An empty message cannot be delivered');
  const currency = required(args, 'currency');
  if (!/^[A-Z]{3}$/.test(currency)) throw new Error('Currency must be a three-letter uppercase code');
  const unitCost = integer(required(args, 'unit-cost-minor'), 'Unit cost');
  const spend = unitCost * recipients.length;
  if (!Number.isSafeInteger(spend)) throw new Error('Campaign spend exceeds safe integer precision');
  const scope = {project, phase, destination:root, campaign, audience, audienceSha256:sha256(stableJson(recipients)),
    recipientCount:recipients.length, messageSha256:sha256(body), currency, unitCostMinor:unitCost,
    maxSpendMinor:integer(ceiling, 'Approved maximum')};
  return {scope, recipients, body, spend};
}

function save(file, data) {
  const temp = path.join(path.dirname(file), '.' + randomUUID());
  fs.writeFileSync(temp, JSON.stringify(data, null, 2) + '\n', {flag:'wx', mode:0o600});
  try { fs.renameSync(temp, file); } finally { fs.rmSync(temp,{force:true}); }
}

function matchingDelivery(maildir, name, body) {
  const direct = path.join(maildir, 'new', name);
  const matches = fs.existsSync(direct) ? [direct] : fs.readdirSync(path.join(maildir,'cur'))
    .filter(entry => entry === name || entry.startsWith(name + ':2,')).map(entry => path.join(maildir, 'cur', entry));
  if (!matches.length) return false;
  if (matches.length !== 1 || !fs.lstatSync(matches[0]).isFile() ||
      !fs.readFileSync(matches[0]).equals(body)) throw new Error('Delivered message conflicts with the approved bytes');
  return true;
}

function deliver(request, stateDir, authority) {
  const {scope, recipients, body, spend} = request;
  // A campaign ID identifies one send in a project and phase, across all subsequent replays.
  const key = sha256(stableJson([scope.project, scope.phase, scope.campaign]));
  const file = path.join(stateDir, key + '.json');
  return withDecisionLock(path.join(stateDir, key + '.lock'), () => {
    const state = fs.existsSync(file) ? JSON.parse(fs.readFileSync(file,'utf8'))
      : {authority, scope, delivered:[], pending:null, receipt:null};
    if (state.authority !== authority || stableJson(scope) !== stableJson(state.scope)) {
      throw new Error('This campaign ID already has a different delivery. Choose a new ID and obtain owner approval.');
    }
    if (state.receipt) return state.receipt;
    const maildirs = new Map();
    for (const id of recipients) {
      const mailbox = directory(path.join(scope.destination,id));
      for (const subdir of ['new','cur','tmp']) directory(path.join(mailbox,subdir));
      maildirs.set(id,mailbox);
    }
    for (const id of recipients) {
      if (state.delivered.includes(id)) continue;
      const maildir = maildirs.get(id);
      const name = 'kbd-' + key;
      if (state.pending === id) {
        // A recipient may have consumed the message after publication but before
        // acknowledgement. Never retry an ambiguous external effect automatically.
        if (!matchingDelivery(maildir,name,body)) throw new Error('Uncertain delivery to ' + id + '. Owner must reconcile before resuming.');
      } else {
        state.pending = id;
        save(file,state);
        const tmp = path.join(maildir,'tmp',randomUUID());
        fs.writeFileSync(tmp, body, {flag:'wx',mode:0o600});
        try { fs.linkSync(tmp,path.join(maildir,'new',name)); }
        finally { fs.rmSync(tmp,{force:true}); }
      }
      state.delivered.push(id);
      state.pending = null;
      save(file,state);
    }
    state.receipt = {action:'campaign.send', result:'delivered', campaign:scope.campaign, audience:scope.audience,
      audienceSha256:scope.audienceSha256, delivered:state.delivered.length, messageSha256:scope.messageSha256,
      destination:scope.destination, spendMinor:spend, currency:scope.currency, authority, at:new Date().toISOString()};
    save(file,state);
    return state.receipt;
  });
}

function main() {
  const [op,...argv] = process.argv.slice(2);
  if (!['template','send'].includes(op)) throw new Error('Use template or send; see the campaign delivery guide');
  const flags = ['project','phase','delivery-root','campaign','audience','recipients','message','unit-cost-minor','currency',
    ...(op === 'template' ? ['authorizer','max-spend-minor'] : ['authorization','signature'])];
  const {values:args} = parseArgs({args:argv,options:Object.fromEntries(flags.map(key => [key,{type:'string'}]))});
  if (op === 'template') {
    const request = inputs(args,required(args,'max-spend-minor'));
    if (request.spend > request.scope.maxSpendMinor) throw new Error('Campaign cost exceeds proposed maximum');
    return ownerDecision('campaign.send',required(args,'authorizer'),request.scope);
  }
  const project = fs.realpathSync(required(args,'project'));
  const destination = fs.realpathSync(required(args,'delivery-root'));
  const stateDir = directory(path.join(destination,'.kbd-delivery'));
  let authority, request, refusal;
  try {
    const proof = readApproval(required(args,'authorization'),required(args,'signature'));
    const signed = JSON.parse(proof.manifest);
    request = inputs(args,signed.maxSpendMinor);
    const grant = ownerDecision('campaign.send',signed.approver,request.scope);
    // Trust is attached to the destination and provisioned by its operator.
    // A caller's XDG config or proposed signer list cannot authorize delivery.
    authority = verifyApproval(proof,grant,path.join(destination,'.kbd-campaign-allowed-signers'));
    if (request.spend > request.scope.maxSpendMinor) throw new Error('Approved spend ceiling exceeded');
  } catch (error) {
    refusal = error.message;
  }
  const decision = decideExecution({mode:executionMode(project),phase:required(args,'phase'),state:'ready',action:'campaign.send',
    authorized:!refusal, nextAction:'The campaign owner must approve this exact message, destination, audience and budget or cancel the send.'});
  // A method or observation-mode preference cannot mint an owner release grant.
  if (refusal || decision.decision === 'refuse') {
    const handoff = {...decision, record:true, effect:'refused', result:'STOP', stopReason:'AWAITING_OWNER',
      owner:'campaign owner', campaign:args.campaign, scopeDigest:request && sha256(stableJson(request.scope)),
      diagnostic:refusal ?? decision.reason};
    recordExecutionDecision(stateDir,handoff);
    process.exitCode = 2;
    return handoff;
  }
  return deliver(request,stateDir,authority);
}

try { console.log(JSON.stringify(main())); }
catch (error) { console.error('kbd-campaign-deliver: ' + error.message); process.exitCode = 2; }
