#!/usr/bin/env python3
"""W7-08b: leg drift, named mutation anchors, and build-error adjudication."""
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest

HERE=Path(__file__).resolve().parent
ROOT=HERE.parent
sys.path.insert(0,str(HERE))

class LegRosterWitnesses(unittest.TestCase):
    def test_staff_cache_cleanup_controls(self):
        # Keep the cleanup controls in the existing staff/CI infrastructure leg.
        run=subprocess.run([sys.executable,str(HERE/'test_staff_cleanup.py')],text=True,capture_output=True)
        self.assertEqual(run.returncode,0,run.stdout+run.stderr)

    def test_workspace_tests_all_features_is_executed_by_staff_and_ci(self):
        import feature_test_coverage as coverage
        legs=coverage.ci_legs(None)
        matches=[leg for leg in legs if '-p' in leg['argv'] and 'openapp-workspace-tests' in leg['argv'] and '--all-features' in leg['argv']]
        self.assertTrue(matches,
            'named leg drift: staff executes workspace-tests-all-features, but no executable CI world carries that same package/world')

    def test_ten_mutants_have_current_named_source_anchors(self):
        path=HERE/'mutants.toml'
        if path.exists():
            pins=tomllib.loads(path.read_text())['mutant']
            self.assertEqual(len(pins),10)
            self.assertEqual(len({pin['name'] for pin in pins}),10)
            for pin in pins:
                self.assertTrue(pin['test'],pin['name'])
                self.assertEqual((ROOT/pin['source']).read_text().count(pin['anchor']),1,pin['name'])
        else:
            stale=[];pins=[]
            for script in ('mutation-spotcheck.sh','mutation-spotcheck-i18n.sh'):
                for line in (HERE/script).read_text().splitlines():
                    value=line.strip().rstrip(',')
                    if not value.startswith('"crates/') or '@caught@' not in value:continue
                    source,number,old,new,expected,description=value.strip('"').split('@',5)
                    pins.append(source+':'+number)
                    actual=(ROOT/source).read_text().splitlines()[int(number)-1]
                    if old not in actual:stale.append(source+':'+number+' '+description)
            self.assertEqual(len(pins),10,'the two existing mutation drivers must be measured together')
            self.assertFalse(stale,'line-pinned mutants do not reach their current source: '+json.dumps(stale,indent=2))

    def test_generated_workflow_is_exact_and_staff_final_stays_last(self):
        import generate_ci
        import leg_roster
        self.assertEqual((ROOT/'.github/workflows/ci.yml').read_text(),generate_ci.render())
        rows=leg_roster.staff_rows()
        self.assertEqual(rows[-1]['name'],'workspace-tests')
        world=next(row for row in rows if row['name']=='workspace-tests-all-features')
        self.assertTrue(world['blocking']);self.assertEqual(world['world'],'all-features')
        self.assertEqual(world['transcript'],'staff_test-workspace-tests-all-features.log')

    def test_one_blocking_change_reaches_ci_and_staff(self):
        import generate_ci
        import leg_roster
        import run_staff
        from unittest.mock import patch
        with tempfile.TemporaryDirectory() as temporary:
            root=Path(temporary).resolve();(root/'scripts').mkdir();(root/'.github/workflows').mkdir(parents=True)
            source=(ROOT/'scripts/legs.toml').read_text()
            marker='name = "feature-drift"'
            at=source.index(marker);end=source.find('[[leg]]',at)
            block=source[at:end].replace('blocking = true','blocking = false')
            source=source[:at]+block+source[end:]
            (root/'scripts/legs.toml').write_text(source)
            shutil.copyfile(ROOT/'.github/workflows/ci.template.json',root/'.github/workflows/ci.template.json')
            row=leg_roster.table(root)['feature-drift'];self.assertFalse(row['blocking'])
            workflow=generate_ci.workflow(root)
            step=next(step for step in workflow['jobs']['lint-linux']['steps'] if '[feature-drift]' in step.get('name',''))
            self.assertTrue(step['continue-on-error'])
            logdir=root/'logs';logdir.mkdir()
            def failed(argv,env,path):path.write_text('controlled finding\n');return 1
            with patch.object(run_staff,'stream',side_effect=failed):
                receipt=run_staff.execute(row,{'CARGO_TARGET_DIR':str(root),'OPENAPP_STAFF_CARGO':'cargo'},logdir)
            self.assertEqual(receipt['verdict'],'ADVISORY');self.assertEqual(receipt['result'],0)

    def test_windows_job_retains_native_clippy_and_pinned_deny(self):
        import copy
        import generate_ci
        import leg_roster
        rows=leg_roster.table()
        native=rows['cargo-clippy-windows']
        self.assertEqual(native['ci_jobs'],['windows'])
        self.assertTrue(native['blocking']);self.assertFalse(native['staff'])
        self.assertEqual(native['world'],'default')
        self.assertIn('windows',rows['cargo-deny-check']['ci_jobs'])
        self.assertTrue(rows['cargo-deny-check']['blocking'])

        def check(workflow):
            job=workflow['jobs']['windows'];steps=job['steps']
            self.assertEqual(job['runs-on'],'windows-latest')
            for env in (workflow.get('env',{}),job.get('env',{})):
                self.assertNotIn('OPENAPP_WINDOWS_CHECK_ONLY',env)
            def one(marker):
                found=[(i,step) for i,step in enumerate(steps) if marker in step.get('name','')]
                self.assertEqual(len(found),1,marker)
                return found[0]
            clippy_index,clippy=one('[cargo-clippy-windows]')
            build_index,_=one('[cargo-build]')
            deny_index,deny=one('[cargo-deny-check]')
            self.assertEqual(clippy['run'],'cargo clippy --workspace --all-targets -- -D warnings')
            self.assertEqual(deny['run'],'cargo deny check')
            self.assertLess(clippy_index,build_index)
            for step in (clippy,deny):
                self.assertFalse(step.get('continue-on-error',False))
                self.assertNotIn('OPENAPP_WINDOWS_CHECK_ONLY',step.get('env',{}))
            installers=[(i,step) for i,step in enumerate(steps) if step.get('name')=='Install cargo-deny']
            self.assertEqual(len(installers),1)
            index,installer=installers[0]
            self.assertEqual(installer['run'],'cargo install --locked cargo-deny --version 0.19.4')
            self.assertLess(index,deny_index)

        workflow=generate_ci.workflow();check(workflow)
        for marker in ('[cargo-clippy-windows]','[cargo-deny-check]'):
            broken=copy.deepcopy(workflow)
            broken['jobs']['windows']['steps']=[step for step in broken['jobs']['windows']['steps'] if marker not in step.get('name','')]
            with self.subTest(removed=marker),self.assertRaises(AssertionError):
                check(broken)
        broken=copy.deepcopy(workflow)
        installer=next(step for step in broken['jobs']['windows']['steps'] if step.get('name')=='Install cargo-deny')
        installer['run']='cargo install cargo-deny'
        with self.subTest(unpinned_deny=True),self.assertRaises(AssertionError):
            check(broken)
        broken=copy.deepcopy(workflow)
        broken['jobs']['windows'].setdefault('env',{})['OPENAPP_WINDOWS_CHECK_ONLY']='1'
        with self.subTest(check_only_native_job=True),self.assertRaises(AssertionError):
            check(broken)

    def test_invalid_roster_does_not_silently_drop_a_leg(self):
        import leg_roster
        with tempfile.TemporaryDirectory() as temporary:
            root=Path(temporary).resolve();(root/'scripts').mkdir()
            source=(ROOT/'scripts/legs.toml').read_text().replace('"workspace-tests-all-features",','',1)
            (root/'scripts/legs.toml').write_text(source)
            with self.assertRaisesRegex(ValueError,'staff_order'):leg_roster.load(root)

    def test_named_cargo_targets_resolve_from_the_shared_roster(self):
        import gate_roster
        import leg_roster
        import shlex
        roster=gate_roster.load(ROOT)
        targets={member['name']:{target['name'] for target in member['targets'] if 'test' in target['kind']} for member in roster['members']}
        measured=0
        for row in leg_roster.load()['leg']:
            for line in row['command'].replace('\\\n',' ').splitlines():
                line=line.strip()
                if not line.startswith('cargo '):continue
                argv=shlex.split(line)
                if '--test' not in argv:continue
                package=argv[argv.index('-p')+1] if '-p' in argv else argv[argv.index('--package')+1]
                for i,token in enumerate(argv[:-1]):
                    if token=='--test':
                        measured+=1
                        self.assertIn(argv[i+1],targets[package],row['name']+': '+line)
        self.assertGreaterEqual(measured,7,'the seven historical folded-target leads must stay represented')

    def test_target_precedence_full_stress_and_miri_subtarget(self):
        import run_staff
        import leg_roster
        from unittest.mock import patch
        with tempfile.TemporaryDirectory() as temporary:
            root=Path(temporary).resolve();logs=root/'logs';logs.mkdir()
            with patch.dict(os.environ,{'CARGO_TARGET_DIR':str(root/'caller'),'OPENAPP_STAFF_TARGET':str(root/'explicit')},clear=True):
                self.assertEqual(run_staff.target_dir(),root/'explicit')
            with patch.dict(os.environ,{'CARGO_TARGET_DIR':str(root/'caller'),'CARGO':'cargo','PROPTEST_CASES':'7'},clear=True):
                self.assertEqual(run_staff.target_dir(),root/'caller')
                with patch.object(run_staff.shutil,'which',return_value=None):
                    env=run_staff.prepare_env(root/'caller',True)
                self.assertEqual(env['PROPTEST_CASES'],'256');self.assertEqual(env['OPENAPP_STRESS_DIVISOR'],'1')
            observed=[]
            def passed(argv,env,log):observed.append(env);log.write_text('miri fixture passed\n');return 0
            with patch.object(run_staff.subprocess,'run',return_value=subprocess.CompletedProcess([],0)),patch.object(run_staff,'stream',side_effect=passed):
                receipt=run_staff.execute(leg_roster.table()['miri-trace-soundness'],env,logs)
            self.assertEqual(receipt['verdict'],'PASS')
            self.assertEqual(observed[0]['CARGO_TARGET_DIR'],str(root/'caller'/'miri'))
            env['OPENAPP_MIRI_CACHE']=str(root/'warm-miri')
            with patch.object(run_staff.subprocess,'run',return_value=subprocess.CompletedProcess([],0)),patch.object(run_staff,'stream',side_effect=passed):
                receipt=run_staff.execute(leg_roster.table()['miri-trace-soundness'],env,logs)
            self.assertEqual(receipt['verdict'],'PASS');self.assertEqual(observed[-1]['CARGO_TARGET_DIR'],str(root/'warm-miri'))

    def test_cargo_test_fallback_returns_its_raw_failure(self):
        import run_staff
        import leg_roster
        from unittest.mock import patch
        with tempfile.TemporaryDirectory() as temporary:
            root=Path(temporary).resolve();observed=[]
            def failed(argv,env,log):observed.append(argv);log.write_text('raw failure\n');return 101
            with patch.object(run_staff,'stream',side_effect=failed):
                receipt=run_staff.execute(leg_roster.table()['workspace-tests'],{'CARGO_TARGET_DIR':str(root),'CARGO':'cargo'},root,('--workspace','--release'))
            self.assertEqual(receipt['verdict'],'RAW_FAIL');self.assertEqual(receipt['result'],101)
            self.assertEqual(observed[0][-3:],['test','--workspace','--release'])

    def test_generated_and_staff_adjudication_share_host_sections(self):
        import generate_ci
        from known_red import host_sections
        self.assertEqual(host_sections('linux'),('default','linux'))
        self.assertEqual(host_sections('darwin'),('default',))
        self.assertEqual(host_sections('win32'),('default',))
        steps=[step for job in generate_ci.workflow()['jobs'].values() for step in job['steps']]
        commands=[step['run'] for step in steps if 'known_red_gate.py --host-sections' in step.get('run','')]
        import leg_roster
        enrolled=sum(len(row['ci_jobs']) for row in leg_roster.load()['leg'] if row.get('kind')=='nextest-adjudicated')
        self.assertEqual(len(commands),enrolled);self.assertGreater(enrolled,0)
        row=leg_roster.table()['workspace-tests-all-features']
        self.assertIn('--host-sections',generate_ci.adjudicated(row,True))

    def test_ci_setup_exports_and_caches_the_caller_target(self):
        import generate_ci
        for job in generate_ci.workflow()['jobs'].values():
            for step in job['steps']:
                if step.get('uses')=='actions/cache@v4':
                    for key in ('key','restore-keys'):self.assertIn('${{ env.OPENAPP_CACHE_PREFIX }}',step['with'][key])
        setup=(ROOT/'.github/actions/setup-rust/action.yml').read_text()
        helper=ROOT/'.github/actions/setup-rust/export_target.py'
        # Execute the same policy used by CI; do not duplicate Bash expansion
        # or substitute a test-only implementation on Windows.
        step=setup.split('    - name: Build into the workspace target dir',1)[1].split('    - name:',1)[0]
        self.assertIn("if: runner.os != 'Windows'",step)
        self.assertIn('run: python3 "${GITHUB_ACTION_PATH}/export_target.py"',step)
        self.assertIn('${{ env.CARGO_TARGET_DIR }}',setup)
        for line in setup.splitlines():
            if '-cargo-' in line:self.assertIn('${{ env.OPENAPP_CACHE_PREFIX }}',line)
        with tempfile.TemporaryDirectory() as temporary:
            root=Path(temporary).resolve();environment=root/'github-env'
            for given,expected in [('',str(root/'workspace'/'target')),(str(root/'caller target'),str(root/'caller target'))]:
                env=dict(os.environ,CARGO_TARGET_DIR=given,GITHUB_WORKSPACE=str(root/'workspace'),GITHUB_ENV=str(environment))
                environment.write_text('')
                subprocess.run([sys.executable,str(helper)],env=env,check=True)
                self.assertEqual(environment.read_text(),'CARGO_TARGET_DIR='+expected+'\n')

    def build_failure_fixture(self):
        with tempfile.TemporaryDirectory() as temporary:
            root=Path(temporary).resolve();scripts=root/'scripts';scripts.mkdir()
            # Copy the entry points and their Python/TOML dependencies; no live
            # checkout file is ever changed by this regression fixture.
            for source in HERE.iterdir():
                if source.is_file() and source.suffix in ('.py','.toml','.txt'):
                    shutil.copyfile(source,scripts/source.name)
            shutil.copyfile(HERE/'mutation-spotcheck.sh',scripts/'mutation-spotcheck.sh')
            files={
                'crates/openapp-text/src/edit_history.rs':{579:'is_none() && self.inner',589:'range.start <= range.end',633:'!replace_was_external'},
                'crates/openapp-text/src/caret.rs':{1419:'c.position == primary_pos_after'},
            }
            for name,anchors in files.items():
                path=root/name;path.parent.mkdir(parents=True,exist_ok=True)
                lines=['// fixture']*max(anchors)
                for number,text in anchors.items():lines[number-1]=text
                path.write_text('\n'.join(lines)+'\n')
            subprocess.run(['git','init','-q',str(root)],check=True)
            subprocess.run(['git','-C',str(root),'add','scripts','crates'],check=True)
            subprocess.run(['git','-C',str(root),'-c','user.name=Fixture','-c','user.email=fixture@example.invalid','commit','-qm','fixture'],check=True)
            originals={}
            for name in files:
                path=root/name;path.write_text(path.read_text()+'// uncommitted fixture change\n');originals[name]=path.read_bytes()
            bin_dir=root/'bin';bin_dir.mkdir();cargo=bin_dir/'cargo'
            if os.name=='nt':
                # Windows has no shebang execution. Like test_known_red.py,
                # resolve a cargo.cmd wrapper that invokes this Python only.
                (bin_dir/'cargo.py').write_text(
                    'import os, sys\n'
                    'from pathlib import Path\n'
                    'print("SIMULATED_BUILD_FAILURE_101: could not compile fixture", file=sys.stderr)\n'
                    'with Path(os.environ["FAKE_CARGO_CALLS"]).open("a", encoding="utf-8") as log: log.write("invoked\\n")\n'
                    'sys.exit(101)\n',encoding='utf-8')
                cargo=bin_dir/'cargo.cmd'
                cargo.write_text(f'@"{sys.executable}" "%~dp0cargo.py" %*\r\n',encoding='utf-8',newline='')
                nextest=bin_dir/'cargo-nextest.cmd'
                shutil.copyfile(cargo,nextest)
            else:
                cargo.write_text('#!/bin/sh\necho "SIMULATED_BUILD_FAILURE_101: could not compile fixture" >&2\necho invoked >> "$FAKE_CARGO_CALLS"\nexit 101\n');cargo.chmod(0o755)
                nextest=bin_dir/'cargo-nextest'
                shutil.copyfile(cargo,nextest);nextest.chmod(0o755)
            env=dict(os.environ,PATH=str(bin_dir)+os.pathsep+os.environ['PATH'],CARGO=str(cargo),OPENAPP_CARGO=str(cargo),CARGO_TARGET_DIR=str(root/'target'),FAKE_CARGO_CALLS=str(root/'calls'))
            self.assertEqual(Path(shutil.which('cargo-nextest',path=env['PATH'])).resolve(),nextest.resolve(),
                'mutation fixture must resolve only its fake nextest, never a live compiler')
            # The shell entry is only this canonical Python delegation.
            self.assertIn('exec python3 "$(dirname "$0")/mutation_spotcheck.py" --family text "$@"',
                (scripts/'mutation-spotcheck.sh').read_text())
            run=subprocess.run([sys.executable,str(scripts/'mutation_spotcheck.py'),'--family','text'],cwd=root,env=env,text=True,capture_output=True)
            self.assertTrue((root/'calls').exists(),'the compiler failure must actually execute')
            self.assertEqual((root/'calls').read_text().splitlines(),['invoked'])
            reports=list((root/'target'/'mutation-spotcheck').glob('*/receipts.json'))
            self.assertEqual(len(reports),1,'actual mutation-driver receipt required')
            rows=json.loads(reports[0].read_text())
            self.assertEqual(len(rows),1)
            self.assertEqual(rows[0]['baseline']['exit'],101)
            self.assertEqual(rows[0]['baseline']['reason'],'build/runner exit 101')
            self.assertEqual(rows[0]['verdict'],'NOTRUN')
            return run,originals,{name:(root/name).read_bytes() for name in originals}

    def test_build_failure_is_not_scored_as_caught(self):
        run,_,_=self.build_failure_fixture()
        self.assertNotEqual(run.returncode,0,'a build failure was falsely scored as a caught mutant: '+run.stdout+run.stderr)
        self.assertIn('NOTRUN',run.stdout+run.stderr)
        self.assertNotIn('CAUGHT',run.stdout+run.stderr)

    def test_failed_mutation_preserves_existing_source_edits(self):
        _,before,after=self.build_failure_fixture()
        self.assertEqual(before,after,'mutation recovery discarded existing source edits')

if __name__=='__main__':unittest.main(verbosity=2)
