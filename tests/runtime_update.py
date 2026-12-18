"""Real bootstrap, updater and session tree with ephemeral signed Linux stand-ins."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from tempfile import TemporaryDirectory
from threading import Thread
import hashlib
import json
import os
import signal
import subprocess
from launcher import await_condition, base, build_guard, fixture, put, state

# A native stand-in for the signed ARM download. Forward to the test harness,
# log which roles came from the slot and simulate failures before Rust starts.
shim = r"""
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
int main(int argc, char **argv) {
    if (argc != 2) return 4;
    FILE *log = fopen("roles", "a");
    fprintf(log, "%s %s\n", argv[0], argv[1]);
    fclose(log);
    setenv("FOLIO_FIXTURE_EXE", argv[0], 1);
    if (!strcmp(argv[1], "--runtime-v1")) {
        if (!strcmp(getenv("CASE"), "stall")) sleep(60);
        if (!strcmp(getenv("CASE"), "exit")) return 0;
    }
    execv("./native-v2/folio", argv);
    return 3;
}
"""

sign = """
import {generateKeyPairSync,sign} from 'node:crypto';
import {readFileSync} from 'node:fs';
import {envelope} from './updates-worker/scripts/release.mjs';
const {privateKey,publicKey} = generateKeyPairSync('ed25519');
const editor = readFileSync(process.argv[1]);
const make = role => envelope(privateKey,role,'800.12.0',editor,['Runtime trial']);
const legacy = make('kindle'), runtime = make('kindle-runtime');
const payload = JSON.stringify({...JSON.parse(runtime.payload),runtimeProtocol:2});
const future = {payload,signature:sign(null,Buffer.from(payload),privateKey).toString('base64')};
console.log(JSON.stringify({legacy,runtime,future,
    publicKey: publicKey.export({type:'spki',format:'der'}).subarray(-32).toString('base64')}));
"""

class Releases(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        prefix = '/javiersuweijie/kindle-folio/releases/'
        if self.path == prefix+'latest/download/manifest.json':
            data = json.dumps({'targets': self.server.targets}).encode()
        elif self.path == prefix+'download/v800.12.0/folio-kindle':
            data = self.server.data
        else:
            self.send_error(404)
            return
        self.send_response(200)
        self.send_header('Content-Length',str(len(data)))
        self.end_headers()
        self.wfile.write(data)

def exercise(root, server):
    guard = root/'guard'
    build_guard(guard)
    binary = root/'shim'
    subprocess.run(['cc','-x','c','-','-o',binary], input=shim, text=True, check=True)
    signed = json.loads(subprocess.check_output(['node','--input-type=module','-e',sign,binary],cwd=base))
    data = binary.read_bytes()
    digest = hashlib.sha256(data).hexdigest()
    trust = json.dumps(dict(origin=f'http://127.0.0.1:{server.server_port}',publicKey=signed['publicKey']))
    for case in ('trial','confirmed','rollback','slotB','failedB','swapped','legacy','future','tampered','partial','corrupt',
                 'interrupted','safe','stall','exit','guardhang','activehang','powerhang','badpanel','crash','sleep','wake'):
        d = root/case
        updates = d/'updates'
        slots = updates/'runtime-v1'
        active = slots/'active.json'
        roles = d/'roles'
        def current():
            return json.loads(active.read_text())

        def prepare(env):
            put(updates/'trust.json',trust)
            put(updates/'settings.json','{"manual":true,"last":123,"skipped":"800.12.0"}')
            put(updates/'active.json','{"active":"a","pending":"b"}')
            server.data = data
            target = signed.get(case, signed['runtime'])
            if case == 'tampered':
                target = dict(target,signature=signed['legacy']['signature'])
            server.targets = {'kindle':signed['legacy'],'kindle-runtime':target}
            def job(action,success=True):
                result = subprocess.run([guard,action],cwd=d, env=dict(env,
                    FOLIO_BOOTSTRAP_PROTOCOL='2',TEST_DIGEST=digest), capture_output=True,timeout=8)
                assert (result.returncode==0)==success, (case,action,result.stderr)
            if case in ('legacy','future','tampered'):
                job('check',False)
                assert not (slots/'latest.json').exists()
                return
            job('check')
            prefs = json.loads((slots/'settings.json').read_text())
            assert prefs['manual'] and prefs['skipped']==''
            if case=='partial':
                server.data = data[:-3]
                job('download',False)
                assert not active.exists() and not list(slots.rglob('download.partial'))
                return
            job('download')
            assert current()['pending']=='a'
            if case=='swapped':
                put(slots/'slot-a/release.json',json.dumps(signed['legacy']))
            if case in ('slotB','failedB'):
                # A second install must use the other slot. A failed B cannot
                # replace the confirmed A, even with an intact signature.
                put(active,json.dumps(dict(current(),active='a',previous='',pending=None)))
                job('download')
                assert current()['pending']=='b' and (slots/'slot-a/folio').read_bytes()==data
            if case=='corrupt':
                (slots/'slot-a/folio').write_bytes(data[:-1]+bytes([data[-1]^1]))
            if case=='interrupted':
                put(active,json.dumps(dict(current(),trial='a',pending=None)))
            if case in ('confirmed','rollback','activehang'):
                put(active,json.dumps(dict(current(),active='a',previous='',pending=None)))
            if case=='rollback':
                (d/'force-rollback').touch()
            if case=='safe':
                (d/'safe-mode').touch()
            if case=='sleep':
                (d/'wake-resume-off').touch()

        def log():
            return (d/'folio-v2.log').read_text()
        try:
            with fixture(d,case if case in ('exit','stall','badpanel') else 'normal',guard,prepare) as (proc,children):
                if case not in ('stall','exit'):
                    await_condition(lambda:(d/'session/alive').exists(),'first heartbeat')
                    if case=='safe':
                        assert 'hybrid=false' in log()
                    else:
                        await_condition(lambda:(d/'session/quiet').exists(),'UI ownership')
                    if case in ('guardhang','activehang','powerhang'):
                        (d/'session/pen-on').touch()
                        os.kill(int((d/'supervisorpid').read_text()),signal.SIGSTOP)
                        if case=='powerhang':
                            put(d/'sys/state','screenSaver')
                            put(d/'event','goingToScreenSaver')
                    elif case in ('crash','failedB'):
                        (d/'crash').touch()
                    elif case in ('sleep','wake'):
                        put(d/'sys/state','screenSaver')
                        put(d/'event','goingToScreenSaver')
                        if case=='wake':
                            await_condition(lambda:'screensaver confirmed' in log(),'native sleep')
                            assert current()['trial']=='a' and not current()['active']
                            (d/'event').unlink()
                            put(d/'sys/state','active')
                            put(d/'wake-event','outOfScreenSaver')
                            await_condition(lambda:roles.read_text().count('--device')==2,'resumed same slot')
                            await_condition(lambda:(d/'session/alive').exists(),'wake heartbeat')
                            (d/'close').touch()
                    else:
                        (d/'close').touch()
                rc = proc.wait(timeout=7)
                assert (rc!=0)==(case in ('stall','exit','guardhang','activehang','powerhang','crash','failedB')), (rc,log())
                assert (d/'sys/pillow').read_text().strip()=='enabled'
                assert all(state(child.pid)!='T' for child in children.values())
                assert not (d/'session').exists()
                assert (updates/'active.json').read_text()=='{"active":"a","pending":"b"}'
                assert (d/'notes/keep.md').read_text()=='private notes/keep.md'
                if case in ('slotB','failedB'):
                    assert current()['active']==('a' if case=='failedB' else 'b')
                    assert current()['trial'] is None and current()['pending'] is None
                    assert all('slot-b/folio' in c for c in roles.read_text().splitlines())
                    assert (slots/'slot-a/folio').read_bytes()==data
                    if case=='slotB':
                        assert current()['previous']=='a'
                elif case in ('trial','confirmed','wake'):
                    assert current()['active']=='a' and current()['previous']==''
                    assert current()['trial'] is None
                    calls = roles.read_text().splitlines()
                    assert all('slot-a/folio' in c for c in calls)
                    assert [c.split()[-1] for c in calls][:3]==['--runtime-v1','--check-device','--device']
                elif case in ('guardhang','activehang','powerhang','badpanel','stall','exit','sleep','crash'):
                    assert roles.exists() and not current()['active'] and not current()['trial']
                    if case in ('guardhang','activehang','powerhang'):
                        assert 'unresponsive' in log() and (d/'resets').is_file()
                        assert state(int((d/'editorpid').read_text())) in ('-','Z')
                else:
                    assert not roles.exists()
                    if case=='safe':
                        assert current()['pending']=='a'
                    elif active.exists():
                        assert not any(current()[k] for k in ('active','trial','pending'))
                print('PASS signed runtime',case,flush=True)
        except Exception:
            if (d/'folio-v2.log').exists():
                print(log())
            raise

if __name__=='__main__':
    with TemporaryDirectory() as tmp, ThreadingHTTPServer(('127.0.0.1',0),Releases) as server:
        Thread(target=server.serve_forever,daemon=True).start()
        try:
            exercise(Path(tmp),server)
        finally:
            server.shutdown()
