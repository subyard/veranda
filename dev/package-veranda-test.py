#!/usr/bin/env python3
"""Host-free package boundary regressions; real DEB validation is a separate check."""
import importlib.util
import json
from pathlib import Path
import os
import sys
import io
import tarfile
import tempfile
import shutil
import subprocess
import unittest
from unittest.mock import patch
from types import SimpleNamespace

spec=importlib.util.spec_from_file_location('package_veranda',Path(__file__).with_name('package-veranda.py'))
package=importlib.util.module_from_spec(spec);spec.loader.exec_module(package)


check_spec=importlib.util.spec_from_file_location('check_veranda_package',Path(__file__).with_name('check-veranda-package.py'))
checker=importlib.util.module_from_spec(check_spec);check_spec.loader.exec_module(checker)


ui_spec=importlib.util.spec_from_file_location('veranda_package_ui',Path(__file__).parent/'e2e/veranda-package-ui.py')
package_ui=importlib.util.module_from_spec(ui_spec);ui_spec.loader.exec_module(package_ui)


class PackageBoundaryTest(unittest.TestCase):
    def test_only_stable_product_versions_are_accepted(self):
        for version in ['0.0.0','1.2.3','100.200.300']:
            self.assertEqual(package.stable_version(version),version)
        for version in ['', 'v1.2.3','01.2.3','1.2.3-dev','1.2.3+build','1.2','1.2.3\nDepends: injected','../../1.2.3','1.2.3;true','9'*65+'.0.0']:
            with self.assertRaises(ValueError): package.stable_version(version)

    def test_output_cannot_escape_into_sources_or_symlinked_directory(self):
        with tempfile.TemporaryDirectory(dir='/tmp',prefix='veranda-package-test-') as temporary:
            root=Path(temporary);checkout=root/'repo';checkout.mkdir(mode=0o700)
            (root/'alias').symlink_to(checkout,target_is_directory=True)
            with patch.object(package,'ROOT',checkout):
                for path in [checkout,checkout/'output',root,root/'alias/build']:
                    with self.assertRaises(ValueError): package.output_path(path)
                self.assertEqual(package.output_path(checkout/'.build/release'),checkout/'.build/release')

    def test_output_traversal_is_rejected_before_any_source_write(self):
        with tempfile.TemporaryDirectory(dir='/tmp',prefix='veranda-output-test-') as temporary:
            root=Path(temporary);checkout=root/'repo';checkout.mkdir(mode=0o700)
            with patch.object(package,'ROOT',checkout):
                for path in [checkout/'.build/../veranda',checkout/'.build/nested/../../dev',checkout/'.build/..',checkout/'.build/../../repo']:
                    with self.subTest(path=path):
                        with self.assertRaises(ValueError):package.output_path(path)
            self.assertEqual(list(checkout.iterdir()),[])
            target=checkout/'.build/target';target.mkdir(parents=True)
            (target/'release').symlink_to(checkout,target_is_directory=True)
            with patch.object(package,'ROOT',checkout):
                with self.assertRaises(ValueError):package.output_path(target)

    def test_owning_source_symlinks_cannot_disappear_from_inventory(self):
        with tempfile.TemporaryDirectory(dir='/tmp',prefix='veranda-inventory-test-') as temporary:
            root=Path(temporary);checkout=root/'repo';checkout.mkdir(mode=0o700)
            external=root/'external';external.mkdir();(external/'lib.rs').write_text('pub fn fixture() {}\n')
            for name in ['client','desktop']:
                crate=checkout/name;crate.mkdir(parents=True);(crate/'Cargo.toml').write_text('[package]\nname="fixture"\nversion="0.1.0"\n')
            (checkout/'client/src').symlink_to(external,target_is_directory=True)
            # Actual rg's default behavior omits the linked directory; no mocked enumeration.
            enumerator=checkout/'dev/source-files.sh';enumerator.parent.mkdir(parents=True)
            enumerator.write_text('cd "$1"\nexec rg --files --hidden --null --no-require-git\n')
            with patch.object(package,'ROOT',checkout):
                with self.assertRaises(ValueError):package.inventory()

    def test_plain_and_notices_reject_symlinked_parent_directories(self):
        with tempfile.TemporaryDirectory(dir='/tmp',prefix='veranda-parent-test-') as temporary:
            root=Path(temporary);external=root/'external';external.mkdir()
            (external/'LICENSE').write_text('External fixture MIT text\n')
            (external/'Cargo.toml').write_text('[package]\n')
            alias=root/'alias';alias.symlink_to(external,target_is_directory=True)
            with self.assertRaises(ValueError):package.plain(alias/'LICENSE')
            metadata={'resolve':{'nodes':[{'id':'fixture@1'}]},'packages':[{'id':'fixture@1','name':'fixture','version':'1.0.0','manifest_path':str(alias/'Cargo.toml'),'source':'registry+https://github.com/rust-lang/crates.io-index','license':'MIT','license_file':None}]}
            with self.assertRaises(ValueError):package.notices(metadata,root/'notices')

    def test_notices_use_actual_text_and_identity_without_cache_paths(self):
        with tempfile.TemporaryDirectory(dir='/tmp',prefix='veranda-notice-test-') as temporary:
            root=Path(temporary);crate=root/'cache/crate';crate.mkdir(parents=True)
            license=crate/'LICENSE';license.write_text('Actual copyright and license fixture\n');license.chmod(0o644)
            (crate/'Cargo.toml').write_text('[package]\nname="crate"\nversion="1.0.0"\n')
            metadata={'resolve':{'nodes':[{'id':'crate@1'}]},'packages':[{'id':'crate@1','name':'crate','version':'1.0.0','manifest_path':str(crate/'Cargo.toml'),'source':'registry+https://github.com/rust-lang/crates.io-index','license':'MIT','license_file':None}]}
            report=package.notices(metadata,root/'notices')
            notice=root/'notices/rust/crate-1.0.0/LICENSE'
            self.assertEqual(notice.read_bytes(),license.read_bytes())
            self.assertEqual(notice.stat().st_mode & 0o777,0o644)
            self.assertNotIn(str(root),(root/'notices/rust-dependencies.json').read_text())
            self.assertEqual(report[0]['notices'][0]['sha256'],package.sha(license))
            metadata['packages'][0]['license_file']='../../outside'
            with self.assertRaises(ValueError): package.notices(metadata,root/'rejected')
            metadata['packages'][0]['license_file']=None
            license.unlink()
            with self.assertRaises(ValueError): package.notices(metadata,root/'missing')

    def test_added_license_text_serves_only_its_exact_crate_and_version(self):
        rows=json.loads((package.ROOT/'dev/crate-licenses/sources.json').read_text())
        self.assertEqual({p.name for p in (package.ROOT/'dev/crate-licenses').iterdir()}-{'sources.json'},{row['file'] for row in rows})
        with tempfile.TemporaryDirectory(dir='/tmp',prefix='veranda-added-test-') as temporary:
            root=Path(temporary);crate=root/'crate';crate.mkdir()
            (crate/'Cargo.toml').write_text('[package]\n')
            registry='registry+https://github.com/rust-lang/crates.io-index'
            def notices(output,**change):
                item={'id':'x','name':'cms','version':'0.2.3','manifest_path':str(crate/'Cargo.toml'),'source':registry,'license':'Apache-2.0 OR MIT','license_file':None}
                return package.notices({'resolve':{'nodes':[{'id':'x'}]},'packages':[dict(item,**change)]},root/output)
            for row in rows:
                report=notices(row['name'],name=row['name'],version=row['version'])
                self.assertEqual(report[0]['notices'][0]['sha256'],row['sha256'])
                self.assertEqual(report[0]['addedText']['source'],row['source'])
                with self.assertRaisesRegex(ValueError,'unavailable'):notices('next',name=row['name'],version=row['version']+'1')
            with self.assertRaisesRegex(ValueError,'unavailable'):notices('other',name='cmsx')
            for name,source in [('git','git+https://example.test/cms'),('registry','registry+https://example.test/index'),('longer',registry+'.example.test')]:
                with self.assertRaisesRegex(ValueError,'unavailable'):notices(name,source=source)
            checkout=root/'checkout'
            shutil.copytree(package.ROOT/'dev/crate-licenses',checkout/'dev/crate-licenses')
            with patch.object(package,'ROOT',checkout):
                (checkout/'dev/crate-licenses'/rows[0]['file']).write_text('changed\n')
                with self.assertRaisesRegex(ValueError,'was changed'):notices('changed')

    @unittest.skipUnless(all(shutil.which(tool) for tool in ['cc','dpkg','dpkg-deb','dpkg-shlibdeps']), 'native Debian package fixture tools')
    def test_published_sdk_control_and_shlibs_are_used_without_installation(self):
        with tempfile.TemporaryDirectory(dir='/tmp',prefix='veranda-sdk-test-') as temporary:
            root=Path(temporary);sdk=root/'sdk';archives=root/'archives';archives.mkdir()
            arch=subprocess.check_output(['dpkg','--print-architecture'],text=True).strip()
            library=sdk/'usr/lib/libfixture.so.0'
            package.write(root/'library.c',b'int fixture(void) { return 1; }\n')
            package.write(root/'main.c',b'extern int fixture(void); int main(void) { return fixture()-1; }\n')
            library.parent.mkdir(parents=True)
            subprocess.run(['cc','-shared','-fPIC','-Wl,-soname,libfixture.so.0',str(root/'library.c'),'-o',str(library)],check=True)
            binary=root/'debian/subyard-veranda/usr/bin/subyard-veranda';binary.parent.mkdir(parents=True)
            subprocess.run(['cc',str(root/'main.c'),'-L'+str(library.parent),'-l:libfixture.so.0','-o',str(binary)],check=True)
            package.write(sdk/'DEBIAN/control',f'Package: libfixture0\nVersion: 1.2.3\nArchitecture: {arch}\nMaintainer: Fixture <fixture@example.test>\nDescription: synthetic package fixture\n'.encode())
            (sdk/'DEBIAN').chmod(0o755)
            package.write(sdk/'DEBIAN/shlibs',b'libfixture 0 libfixture0 (>= 1.2.0)\n')
            archive=archives/'fixture.deb'
            subprocess.run(['dpkg-deb','--root-owner-group','--build',str(sdk),str(archive)],check=True,stdout=subprocess.DEVNULL)
            deps,inputs=package.shared_dependencies([binary],root,archives)
            self.assertIn('libfixture0 (>= 1.2.0)',deps)
            self.assertEqual(inputs,[{'package':'libfixture0','version':'1.2.3','architecture':arch,'archive_sha256':package.sha(archive)}])
            self.assertTrue((root/'sdk-packages/libfixture0/DEBIAN/shlibs').is_file())
            # The dependencies of both programs count, and only the GUI may link more than the C runtime.
            helper=root/'debian/subyard-veranda'/package.HELPER;helper.parent.mkdir(parents=True)
            package.write(root/'helper.c',b'#include <stdio.h>\nint main(void) { return puts("")<0; }\n')
            subprocess.run(['cc',str(root/'helper.c'),'-o',str(helper)],check=True)
            (root/'sdk-packages').rename(root/'first-sdk-packages')
            both,_=package.shared_dependencies([helper,binary],root,archives)
            self.assertIn('libfixture0 (>= 1.2.0)',both)
            self.assertEqual(package.helper_metadata(helper),['libc.so.6'])
            with self.assertRaisesRegex(ValueError,'only the C runtime'):package.helper_metadata(binary)

    def test_archive_rejects_escape_wrong_owner_mode_and_links(self):
        for name,mode,owner,kind in [('../escape',0o644,0,tarfile.REGTYPE),('usr/bin/subyard-veranda',0o755,1000,tarfile.REGTYPE),('usr/share/doc/file',0o666,0,tarfile.REGTYPE),('usr/share/doc/link',0o644,0,tarfile.SYMTYPE)]:
            data=io.BytesIO()
            with tarfile.open(fileobj=data,mode='w') as archive:
                member=tarfile.TarInfo(name);member.mode=mode;member.uid=owner;member.gid=0;member.type=kind
                if kind==tarfile.REGTYPE:
                    member.size=7;archive.addfile(member,io.BytesIO(b'fixture'))
                else:
                    member.linkname='/outside';archive.addfile(member)
            with patch.object(checker.subprocess,'check_output',return_value=data.getvalue()):
                with self.assertRaises(ValueError):checker.checked_archive(Path('fixture.deb'),'fsys')

    def test_only_the_programs_of_the_archive_are_executable_and_nothing_else(self):
        def archive(modes):
            data=io.BytesIO()
            with tarfile.open(fileobj=data,mode='w') as target:
                for name,mode in modes.items():
                    member=tarfile.TarInfo('./'+name);member.mode=mode;member.size=7;target.addfile(member,io.BytesIO(b'fixture'))
            return patch.object(checker.subprocess,'check_output',return_value=data.getvalue())
        self.assertEqual((checker.GUI,checker.HELPER),(package.GUI,package.HELPER))
        good={checker.GUI:0o755,checker.HELPER:0o755,checker.UPDATE:0o755,checker.POLICY:0o644,'usr/share/doc/file':0o644}
        with archive(good):self.assertEqual(set(checker.checked_archive(Path('fixture.deb'),'fsys')),set(good))
        for name,mode in [(checker.UPDATE,0o4755),(checker.UPDATE,0o775),(checker.POLICY,0o755),(checker.HELPER,0o775),(checker.HELPER,0o4755),(checker.HELPER,0o644),('usr/libexec/subyard-veranda/other',0o755)]:
            with self.subTest(name=name,mode=oct(mode)),archive({**good,name:mode}):
                with self.assertRaises(ValueError):checker.checked_archive(Path('fixture.deb'),'fsys')

    def test_plain_input_refuses_symlinks_and_hardlinks(self):
        with tempfile.TemporaryDirectory(dir='/tmp',prefix='veranda-input-test-') as temporary:
            root=Path(temporary);plain=root/'plain';plain.write_text('fixture');plain.chmod(0o644)
            link=root/'link';link.symlink_to(plain)
            with self.assertRaises(ValueError): package.plain(link)
            os.link(plain,root/'hardlink')
            with self.assertRaises(ValueError): package.plain(plain)

    def test_ignored_rust_and_compiled_include_inputs_must_be_in_inventory(self):
        with tempfile.TemporaryDirectory(dir='/tmp',prefix='veranda-omitted-test-') as temporary:
            checkout=Path(temporary)/'repo';crate=checkout/'client';crate.mkdir(parents=True)
            manifest=crate/'Cargo.toml';manifest.write_text('[package]\n')
            module=crate/'hidden.rs';module.write_text('pub fn fixture() {}\n')
            metadata={'packages':[{'manifest_path':str(manifest),'source':None,'targets':[{'src_path':str(module)}]}]}
            with patch.object(package,'ROOT',checkout):
                with self.assertRaises(ValueError):package.workspace_inputs(metadata,[{'path':'client/Cargo.toml'}])
                inputs=[{'path':'client/hidden.rs'}]
                include=crate/'ignored text.txt';include.write_text('fixture include\n')
                depfile=Path(temporary)/'veranda.d'
                depfile.write_text('/tmp/generated: '+str(module)+' '+str(include).replace(' ',r'\ ')+'\n')
                with self.assertRaises(ValueError):package.compiled_inputs(depfile,inputs,checkout/'.build/target')
                inputs.append({'path':'client/ignored text.txt'})
                self.assertEqual(package.compiled_inputs(depfile,inputs,checkout/'.build/target'),['client/hidden.rs','client/ignored text.txt'])

    def test_separate_build_generated_inputs_preserve_public_source_validation(self):
        with tempfile.TemporaryDirectory(dir='/tmp',prefix='veranda-build-root-test-') as temporary:
            root=Path(temporary);checkout=root/'repo';checkout.mkdir()
            module=checkout/'main.rs';module.write_text('fn main() {}');module.chmod(0o644)
            build=root/'shared-build';build.mkdir()
            generated=build/'generated.rs';generated.write_text('pub fn generated() {}');generated.chmod(0o644)
            depfile=root/'veranda.d';depfile.write_text('veranda: '+str(module)+' '+str(generated)+'\n')
            with patch.object(package,'ROOT',checkout):
                self.assertEqual(package.compiled_inputs(depfile,[{'path':'main.rs'}],root/'target',build),['main.rs'])
                with self.assertRaises(ValueError):package.compiled_inputs(depfile,[],root/'target',build)
                foreign=root/'foreign.rs';foreign.write_text('foreign');foreign.chmod(0o644)
                depfile.write_text('veranda: '+str(module)+' '+str(foreign)+'\n')
                with self.assertRaises(ValueError):package.compiled_inputs(depfile,[{'path':'main.rs'}],root/'target',build)
                generated.unlink();generated.symlink_to(module)
                depfile.write_text('veranda: '+str(module)+' '+str(generated)+'\n')
                with self.assertRaises(ValueError):package.compiled_inputs(depfile,[{'path':'main.rs'}],root/'target',build)

    @unittest.skipUnless(shutil.which('bash'), 'Bash guard fixture')
    def test_lifecycle_requires_hosted_runner_or_allocated_vm_lease(self):
        source=Path(__file__).parent.joinpath('e2e/veranda-package.sh').read_text()
        guard='die() {'+source.split('die() {',1)[1].split('[ "$#" = 2 ]',1)[0]
        # Execute only the admission guard, with sudo replaced by a lease fixture.
        with tempfile.TemporaryDirectory(dir='/tmp',prefix='veranda-package-guard-') as temporary:
            sudo=Path(temporary)/'sudo'
            sudo.write_text('#!/bin/bash\n[ "$*" = "-n test -f /run/subyard-e2e-lease.json" ] || exit 2\nexit "$FIXTURE_LEASE_STATUS"\n')
            sudo.chmod(0o755)
            for actions,runner,vm,lease,accepted in [
                    ('','','',0,False), ('true','','',0,False),
                    ('','github-hosted','',0,False), ('false','github-hosted','',0,False),
                    ('true','self-hosted','',0,False), ('true','github-hosted','',1,True),
                    ('','','1',0,True), ('','','1',1,False),
                    ('true','self-hosted','1',0,True), ('true','self-hosted','1',1,False)]:
              for wayland in (False,True):
                accepted_here=accepted and not (wayland and runner=='github-hosted' and actions=='true')
                with self.subTest(actions=actions,runner=runner,vm=vm,lease=lease,wayland=wayland):
                    env=dict(os.environ,PATH=temporary+os.pathsep+os.environ['PATH'],
                        GITHUB_ACTIONS=actions,RUNNER_ENVIRONMENT=runner,SUBYARD_E2E_VM=vm,
                        FIXTURE_LEASE_STATUS=str(lease))
                    result=subprocess.run(['bash','-eu','-c',guard,'guard',*(['--wayland'] if wayland else [])],
                        env=env,capture_output=True,text=True)
                    self.assertEqual(result.returncode==0,accepted_here,result.stderr)

    @unittest.skipUnless(all(shutil.which(tool) for tool in ['bash','dpkg','dpkg-deb']), 'Bash/Debian orchestration fixture tools')
    def test_normal_package_cost_sequence_precedes_fixture_tools(self):
        # Execute real helper orchestration with apt/lease/GTK boundaries replaced
        # by fixture-owned commands. Nothing installs or acquires a lease.
        with tempfile.TemporaryDirectory(dir='/tmp',prefix='veranda-cost-order-') as temporary:
            root=Path(temporary);bin=root/'bin';bin.mkdir();events=root/'events'
            def executable(name,text):
                file=bin/name;file.write_text('#!/bin/bash\n'+text);file.chmod(0o755)
            executable('sudo','if [ "$1" = -n ]; then shift; fi\nif [ "$1" = test ]; then exit 0; fi\nexec "$@"\n')
            executable('apt-get','case " $* " in *" openbox "*) printf "harness\\n" >> "$ORDER_EVENTS";; esac\n')
            executable('dpkg-query','if [ "$2" = subyard-veranda ]; then exit 1; fi\nprintf "base\\t10\\tinstall ok installed\\n"\n')
            debs=[]
            arch=subprocess.check_output(['dpkg','--print-architecture'],text=True).strip()
            for version in ['0.1.0','0.1.1']:
                package.write(root/'stage/DEBIAN/control',f'Package: subyard-veranda\nVersion: {version}\nArchitecture: {arch}\nMaintainer: Fixture <fixture@example.test>\nDescription: fixture\n'.encode())
                (root/'stage/DEBIAN').chmod(0o755)
                deb=root/f'fixture-{version}.deb';debs.append(str(deb))
                subprocess.run(['dpkg-deb','--root-owner-group','--build',str(root/'stage'),str(deb)],check=True,stdout=subprocess.DEVNULL)
            source=Path(__file__).parent.joinpath('e2e/veranda-package.sh').read_text()
            prefix,tail=source.split('\nphase install "$BASE"',1)
            runner=root/'repo/dev/e2e/veranda-package.sh';runner.parent.mkdir(parents=True)
            runner.write_text(prefix+'\nphase() { printf "phase:%s:%s\\n" "$1" "${4:-legacy}" >> "$ORDER_EVENTS"; }\nicons_with_dependencies_only() { printf "icons\\n" >> "$ORDER_EVENTS"; }\nphase install "$BASE"'+tail)
            environment=dict(os.environ,PATH=str(bin)+os.pathsep+os.environ['PATH'],SUBYARD_E2E_VM='1',ORDER_EVENTS=str(events),TMPDIR='/tmp')
            subprocess.run(['bash',str(runner),*debs],check=True,env=environment,stdout=subprocess.DEVNULL,stderr=subprocess.PIPE)
            self.assertEqual(events.read_text().splitlines(),['phase:install:package','phase:upgrade:package','phase:rollback:package','harness','phase:install:gtk','phase:upgrade:gtk','phase:rollback:gtk','icons'])

    def test_cost_metrics_keep_clean_baseline_and_upgrade_rollback_context(self):
        source=Path(__file__).parent.joinpath('e2e/veranda-package.sh').read_text()
        metrics=source.split("<<'PYMETRICS'\n",1)[1].split('\nPYMETRICS',1)[0]
        with tempfile.TemporaryDirectory(dir='/tmp',prefix='veranda-cost-metrics-') as temporary:
            root=Path(temporary)
            def snapshot(name,packages):
                path=root/name;path.write_text(''.join(f'{package}\t{size}\tinstall ok installed\n' for package,size in packages.items()));return path
            baseline=snapshot('clean',{'libbase':10})
            first=snapshot('installed',{'libbase':10,'libgtk':100,'libcairo':50,'openssh-client':20,'subyard-veranda':40})
            next=snapshot('upgraded',{'libbase':10,'libgtk':110,'libcairo':50,'openssh-client':20,'libnew':30,'subyard-veranda':60})
            rollback=snapshot('rolled-back',{'libbase':10,'libgtk':110,'libcairo':50,'openssh-client':20,'libnew':30,'subyard-veranda':40})
            archive=root/'fixture.deb';archive.write_bytes(b'fixture');log=root/'apt.log';log.write_text('')
            for phase,before,after,new,phase_new,delta in [('install',baseline,first,170,170,170),('upgrade',first,next,210,30,40),('rollback',next,rollback,210,0,0)]:
                output=subprocess.check_output(['python3','-',str(baseline),str(before),str(after),str(archive),str(log),phase],input=metrics,text=True)
                fields=dict(field.split('=',1) for field in output.splitlines()[0].split('\t')[2:])
                self.assertEqual(fields['context'],'normal-lifecycle-before-fixture-tools')
                self.assertEqual(int(fields['newOSDependencyInstalledKiB']),new)
                self.assertEqual(int(fields['phaseNewOSDependencyInstalledKiB']),phase_new)
                self.assertEqual(int(fields['phaseOSInstalledSizeDeltaKiB']),delta)


class FakeX11:
    """Scripted X11 state; each property read may advance the observed state."""
    root=1
    def __init__(self,owner=0,properties=None):
        self.owner=owner;self.properties=properties or {}
    def selection_owner(self,name):
        assert name=='WM_S0';return self.owner
    def cardinals(self,window,name):
        return self.properties.get((window,name))


class FakeClock:
    def __init__(self):self.now=0.0
    def __call__(self):return self.now
    def sleep(self,seconds):self.now+=seconds


class PackageX11ReadinessTest(unittest.TestCase):
    def test_window_manager_needs_selection_and_live_self_naming_check_window(self):
        ready={(1,'_NET_SUPPORTING_WM_CHECK'):[7],(7,'_NET_SUPPORTING_WM_CHECK'):[7]}
        self.assertTrue(package_ui.window_manager_ready(FakeX11(5,ready)))
        self.assertFalse(package_ui.window_manager_ready(FakeX11(0,ready)))
        self.assertFalse(package_ui.window_manager_ready(FakeX11(5,{})))
        stale={(1,'_NET_SUPPORTING_WM_CHECK'):[7]}  # The named window is gone.
        self.assertFalse(package_ui.window_manager_ready(FakeX11(5,stale)))
        other={(1,'_NET_SUPPORTING_WM_CHECK'):[7],(7,'_NET_SUPPORTING_WM_CHECK'):[8]}
        self.assertFalse(package_ui.window_manager_ready(FakeX11(5,other)))

    def test_progressing_wait_tolerates_slow_work_and_fails_on_a_stall_or_the_hang_guard(self):
        clock=FakeClock()
        # A cold start that keeps working for longer than the stall bound still succeeds.
        result=package_ui.wait_progressing(lambda:clock.now>=8 and 'ready',lambda:int(clock.now*2),5,60,'cold',clock=clock,sleep=clock.sleep)
        self.assertEqual(result,'ready');self.assertGreaterEqual(clock.now,8)
        clock=FakeClock()
        with self.assertRaisesRegex(TimeoutError,'stalled: no progress for 5 seconds'):
            package_ui.wait_progressing(lambda:False,lambda:min(int(clock.now),2),5,60,'stalled',clock=clock,sleep=clock.sleep)
        self.assertTrue(7<=clock.now<8)
        clock=FakeClock()
        with self.assertRaisesRegex(TimeoutError,'busy: hang guard reached while progressing'):
            package_ui.wait_progressing(lambda:False,lambda:clock.now,5,60,'busy',clock=clock,sleep=clock.sleep)
        self.assertTrue(60<=clock.now<61)

    def test_process_progress_counts_only_live_processes_and_grows_with_work(self):
        with tempfile.TemporaryDirectory(dir='/tmp',prefix='veranda-package-proc-') as temporary:
            proc=Path(temporary)
            for pid,stat,io in [(10,'10 (a b) S 1 1 1 0 -1 0 3 0 5 0 7 11 0 0','rchar: 100\nwchar: 9\nread_bytes: 4096\n'),(11,'11 (x) S 1 1 1 0 -1 0 1 0 0 0 1 1 0 0',None)]:
                (proc/str(pid)).mkdir();(proc/str(pid)/'stat').write_text(stat)
                if io:(proc/str(pid)/'io').write_text(io)
            # Socket and pipe reads (rchar) are not progress; storage reads are.
            self.assertEqual(package_ui.process_progress([10],proc),3+5+7+11+4096)
            self.assertEqual(package_ui.process_progress([10,11,12],proc),3+5+7+11+4096+1+1+1)
        before=package_ui.process_progress([os.getpid()])
        sum(range(3_000_000))
        self.assertGreater(package_ui.process_progress([os.getpid()]),before)

    def test_close_is_requested_until_acknowledged_and_bounded(self):
        clock=FakeClock();sent=[];state={}
        package_ui.request_close(lambda:sent.append(clock.now),lambda:len(sent)>=3,10,state,clock=clock,sleep=clock.sleep)
        self.assertEqual(len(sent),3);self.assertEqual(state['close_requests'],3)
        self.assertTrue(all(b-a>=1 for a,b in zip(sent,sent[1:])))
        clock=FakeClock()
        with self.assertRaisesRegex(TimeoutError,'x11_close_acknowledgement_timeout'):
            package_ui.request_close(lambda:None,lambda:False,3,clock=clock,sleep=clock.sleep)

    def test_close_acknowledgement_is_the_showing_closing_status_label(self):
        class States:
            def __init__(self,showing):self.showing=showing
            def contains(self,state):return state=='showing' and self.showing
        class Node:
            def __init__(self,role,name,showing=True):self.role,self.name,self.showing=role,name,showing
            def get_role(self):return self.role
            def get_name(self):return self.name
            def get_state_set(self):return States(self.showing)
        atspi=SimpleNamespace(Role=SimpleNamespace(LABEL='label',PUSH_BUTTON='button'),StateType=SimpleNamespace(SHOWING='showing'))
        closing='Closing connections\u2026'
        self.assertTrue(package_ui.close_acknowledged([Node('button','Refresh'),Node('label',closing)],atspi))
        self.assertFalse(package_ui.close_acknowledged([Node('label',closing,False)],atspi))
        self.assertFalse(package_ui.close_acknowledged([Node('button',closing),Node('label','Refreshing\u2026')],atspi))

    def test_managed_window_is_the_single_listed_client_of_the_exact_process(self):
        clock=FakeClock();x=FakeX11(5,{(1,'_NET_CLIENT_LIST'):[20,21],(20,'_NET_WM_PID'):[99],(21,'_NET_WM_PID'):[42]})
        self.assertEqual(package_ui.wait_managed_window(x,42,3,clock=clock,sleep=clock.sleep),21)
        for clients in ([],[20],[21,22]):
            with self.subTest(clients=clients):
                clock=FakeClock();state={}
                x=FakeX11(5,{(1,'_NET_CLIENT_LIST'):clients,(20,'_NET_WM_PID'):[99],(21,'_NET_WM_PID'):[42],(22,'_NET_WM_PID'):[42]})
                with self.assertRaisesRegex(TimeoutError,r'x11_managed_window_timeout \(managed windows: %d\)'%sum(c in (21,22) for c in clients)):
                    package_ui.wait_managed_window(x,42,3,state,clock=clock,sleep=clock.sleep)
                self.assertEqual(state['managed_windows'],sum(c in (21,22) for c in clients))

    def test_activation_is_requested_until_the_window_manager_reports_it(self):
        clock=FakeClock();x=FakeX11(5,{});requests=[];state={}
        def request():
            requests.append(clock.now)
            if len(requests)==2:x.properties[(1,'_NET_ACTIVE_WINDOW')]=[21]
        package_ui.activate_window(x,21,10,request,state,clock=clock,sleep=clock.sleep)
        self.assertEqual(len(requests),2);self.assertGreaterEqual(requests[1]-requests[0],1)
        self.assertEqual(state['activation_requests'],2)
        clock=FakeClock();x=FakeX11(5,{(1,'_NET_ACTIVE_WINDOW'):[20]})
        with self.assertRaisesRegex(TimeoutError,'x11_window_activation_timeout'):
            package_ui.activate_window(x,21,3,lambda:None,clock=clock,sleep=clock.sleep)

    def test_driver_diagnostic_keeps_failure_and_bounded_x11_counts(self):
        with patch('sys.stderr',new_callable=io.StringIO) as stderr:
            package_ui.package_diagnostic('window-managed',None,TimeoutError('x11_managed_window_timeout (managed windows: 0)'),
                                          {'managed_windows':0,'activation_requests':-1,'other':3})
        line=stderr.getvalue().strip()
        self.assertTrue(line.startswith('VERANDA_PACKAGE_UI_DIAGNOSTIC '))
        result=__import__('json').loads(line.split(' ',1)[1])
        self.assertEqual(result['failure'],'x11_managed_window_timeout (managed windows: 0)')
        self.assertEqual(result['x11'],{'managed_windows':0})

    @unittest.skipUnless(shutil.which('Xvfb'), 'private Xvfb display')
    def test_xlib_queries_on_a_real_display_with_a_scripted_window_manager(self):
        import ctypes
        with tempfile.TemporaryDirectory(dir='/tmp',prefix='veranda-package-x11-') as temporary:
            read_fd,write_fd=os.pipe()
            server=subprocess.Popen(['Xvfb','-displayfd',str(write_fd),'-screen','0','640x480x24','-nolisten','tcp'],
                pass_fds=(write_fd,),stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,env=dict(os.environ,TMPDIR=temporary))
            os.close(write_fd)
            try:
                with os.fdopen(read_fd,'rb') as source:display=':'+source.readline().decode().strip()
                x=package_ui.X11(display)
                self.assertFalse(package_ui.window_manager_ready(x))
                self.assertEqual(package_ui.managed_windows(x,42),[])
                self.assertIsNone(package_ui.active_window(x))
                errors=package_ui.X11.errors
                self.assertIsNone(x.cardinals(0x7fffff,'_NET_WM_PID'))  # BadWindow reads as absent.
                self.assertGreater(package_ui.X11.errors,errors)
                wm=package_ui.X11(display);lib=wm.x
                lib.XCreateSimpleWindow.argtypes=[ctypes.c_void_p,ctypes.c_ulong,ctypes.c_int,ctypes.c_int,ctypes.c_uint,ctypes.c_uint,ctypes.c_uint,ctypes.c_ulong,ctypes.c_ulong]
                lib.XCreateSimpleWindow.restype=ctypes.c_ulong
                lib.XChangeProperty.argtypes=[ctypes.c_void_p,ctypes.c_ulong,ctypes.c_ulong,ctypes.c_ulong,ctypes.c_int,ctypes.c_int,ctypes.c_void_p,ctypes.c_int]
                lib.XSetSelectionOwner.argtypes=[ctypes.c_void_p,ctypes.c_ulong,ctypes.c_ulong,ctypes.c_ulong]
                lib.XDestroyWindow.argtypes=[ctypes.c_void_p,ctypes.c_ulong]
                lib.XSync.argtypes=[ctypes.c_void_p,ctypes.c_int]
                def window():return lib.XCreateSimpleWindow(wm.display,wm.root,0,0,1,1,0,0,0)
                def put(target,name,kind,values):
                    data=(ctypes.c_ulong*len(values))(*values)
                    lib.XChangeProperty(wm.display,target,wm.atom(name),wm.atom(kind),32,0,data,len(values))
                owner,check,client=window(),window(),window()
                # A separate selection owner keeps WM_S0 owned after the check window is destroyed.
                lib.XSetSelectionOwner(wm.display,wm.atom('WM_S0'),owner,0)
                put(wm.root,'_NET_SUPPORTING_WM_CHECK','WINDOW',[check]);lib.XSync(wm.display,False)
                self.assertFalse(package_ui.window_manager_ready(x))  # The check window does not name itself yet.
                put(check,'_NET_SUPPORTING_WM_CHECK','WINDOW',[check])
                put(client,'_NET_WM_PID','CARDINAL',[42])
                put(wm.root,'_NET_CLIENT_LIST','WINDOW',[check,client])
                put(wm.root,'_NET_ACTIVE_WINDOW','WINDOW',[client]);lib.XSync(wm.display,False)
                self.assertTrue(package_ui.window_manager_ready(x))
                self.assertEqual(package_ui.managed_windows(x,42),[client])
                self.assertEqual(package_ui.active_window(x),client)
                lib.XDestroyWindow(wm.display,check);lib.XSync(wm.display,False)
                errors=package_ui.X11.errors
                self.assertTrue(x.selection_owner('WM_S0'))
                self.assertFalse(package_ui.window_manager_ready(x))  # A stale check window is not a live manager.
                self.assertGreater(package_ui.X11.errors,errors)
                x.close();wm.close()
            finally:
                server.terminate();server.wait(timeout=5)

    def test_tree_progress_sees_a_real_root_with_or_without_its_own_session(self):
        spec=importlib.util.spec_from_file_location('veranda_probe_progress',Path(__file__).with_name('measure-veranda.py'))
        probe=importlib.util.module_from_spec(spec);spec.loader.exec_module(probe)
        work='import sys\nfor line in sys.stdin: sum(range(2_000_000)); print(flush=True)\n'
        for session in (False,True):
            with self.subTest(new_session=session):
                child=subprocess.Popen([sys.executable,'-I','-c',work],stdin=subprocess.PIPE,stdout=subprocess.PIPE,
                                       text=True,start_new_session=session)
                try:
                    tree=probe.Tree(child.pid)
                    def step():
                        child.stdin.write('\n');child.stdin.flush();child.stdout.readline()
                    step()
                    before=package_ui.tree_progress(tree,probe.processes)
                    step()
                    after=package_ui.tree_progress(tree,probe.processes)
                    self.assertGreater(before,0);self.assertGreater(after,before)
                finally:
                    child.stdin.close();child.wait(timeout=10);child.stdout.close()

    def test_driver_deadline_comes_from_the_launcher(self):
        self.assertEqual(package_ui.driver_end(None,100),128)
        self.assertEqual(package_ui.driver_end('not a number',100),128)
        self.assertEqual(package_ui.driver_end(repr(125.5),100),125.5)
        for value in ('99','100','161','nan','inf'):
            with self.subTest(value=value),self.assertRaisesRegex(ValueError,'invalid_driver_deadline'):
                package_ui.driver_end(value,100)

    @unittest.skipUnless(shutil.which('Xvfb'), 'private Xvfb display')
    def test_lost_x11_connection_raises_and_cleanup_runs(self):
        code=(f"import importlib.util,sys\n"
              f"spec=importlib.util.spec_from_file_location('ui',{str(Path(__file__).parent/'e2e/veranda-package-ui.py')!r})\n"
              "ui=importlib.util.module_from_spec(spec);spec.loader.exec_module(ui)\n"
              "x=ui.X11(sys.argv[1]);print('connected',x.selection_owner('WM_S0'),flush=True);sys.stdin.readline()\n"
              "try: x.cardinals(x.root,'_NET_CLIENT_LIST')\n"
              "except RuntimeError as error: print(error)\n"
              "finally: x.close();print('cleanup ran',flush=True)\n")
        with tempfile.TemporaryDirectory(dir='/tmp',prefix='veranda-package-x11-lost-') as temporary:
            read_fd,write_fd=os.pipe()
            server=subprocess.Popen(['Xvfb','-displayfd',str(write_fd),'-screen','0','640x480x24','-nolisten','tcp'],
                pass_fds=(write_fd,),stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,env=dict(os.environ,TMPDIR=temporary))
            os.close(write_fd)
            try:
                with os.fdopen(read_fd,'rb') as source:display=':'+source.readline().decode().strip()
                client=subprocess.Popen([sys.executable,'-I','-B','-c',code,display],stdin=subprocess.PIPE,stdout=subprocess.PIPE,
                                        stderr=subprocess.PIPE,text=True)
                self.assertEqual(client.stdout.readline(),'connected 0\n')
                server.terminate();server.wait(timeout=5)
                output,errors=client.communicate('\n',timeout=10)
                self.assertEqual(client.returncode,0,errors)
                self.assertEqual(output,'x11_connection_lost\ncleanup ran\n')
            finally:
                if server.poll() is None:server.terminate();server.wait(timeout=5)


class PackageGuiFailureReportTest(unittest.TestCase):
    @unittest.skipUnless(shutil.which('bash'), 'Bash report fixture')
    def test_failed_gtk_phase_prints_launcher_driver_and_app_logs(self):
        source=Path(__file__).parent.joinpath('e2e/veranda-package.sh').read_text()
        report='gui_failure() {'+source.split('\ngui_failure() {',1)[1].split('\nphase() {',1)[0]
        with tempfile.TemporaryDirectory(dir='/tmp',prefix='veranda-package-report-') as temporary:
            state=Path(temporary)
            (state/'gui-upgrade.log').write_text('Traceback\nRuntimeError: GTK package readiness/close driver failed\n')
            (state/'gtk-upgrade-driver-stderr.log').write_text('x'*20000+'\nVERANDA_PACKAGE_UI_DIAGNOSTIC {"phase": "window-activation"}\n')
            result=subprocess.run(['bash','-eu','-c',report+'\ngui_failure upgrade','report'],
                env=dict(os.environ,STATE=temporary),capture_output=True,text=True)
            self.assertEqual(result.returncode,0,result.stderr)
            self.assertIn('RuntimeError: GTK package readiness/close driver failed',result.stderr)
            self.assertIn('VERANDA_PACKAGE_UI_DIAGNOSTIC {"phase": "window-activation"}',result.stderr)
            self.assertIn('gtk-upgrade-xserver-stderr.log is absent',result.stderr)
            self.assertIn('gtk-upgrade-app-stderr.log is absent',result.stderr)
            self.assertLess(len(result.stderr),2*16384+1024)


if __name__=='__main__': unittest.main()
