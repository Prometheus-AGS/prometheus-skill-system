import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { realpathSync } from 'node:fs';
export async function codexDiscovers(project, id, manifest) {
    // Only discovery RPCs are sent. No thread, turn, model, plugin or shell command is started.
    const child = spawn('codex', ['app-server'], { cwd: project, stdio: ['pipe', 'pipe', 'ignore'], shell: false });
    return new Promise(resolve => {
        let done = false, bytes = 0;
        const timer = setTimeout(() => finish(false), 15000);
        const lines = createInterface({ input: child.stdout });
        function finish(value) {
            if (done)
                return;
            done = true;
            clearTimeout(timer);
            lines.close();
            child.stdin.end();
            child.kill();
            resolve(value);
        }
        function send(message) { child.stdin.write(JSON.stringify(message) + '\n'); }
        child.on('error', () => finish(false));
        child.on('exit', () => finish(false));
        child.stdin.on('error', () => finish(false));
        lines.on('line', line => {
            bytes += Buffer.byteLength(line);
            if (bytes > 8 * 1024 * 1024)
                return finish(false);
            try {
                const response = JSON.parse(line);
                if (response.error)
                    return finish(false);
                if (response.id === 1) {
                    send({ method: 'initialized' });
                    send({ id: 2, method: 'skills/list', params: { cwds: [project], forceReload: true } });
                }
                else if (response.id === 2) {
                    const match = response.result?.data?.find((row) => realpathSync(row.cwd) === project);
                    const skills = match?.skills;
                    finish(!!skills?.some(s => s.name === id && s.enabled === true && s.scope === 'repo' && realpathSync(s.path) === manifest));
                }
            }
            catch {
                finish(false);
            }
        });
        send({ id: 1, method: 'initialize', params: { clientInfo: { name: 'prometheus_skills', version: '1' }, capabilities: { experimentalApi: true } } });
    });
}
