"""Pure packaging/installer-source controls. No installation, compiler, or signing."""
from pathlib import Path
import copy,importlib.util,io,json,struct,sys,tempfile,types,unittest,xml.etree.ElementTree as ET,zipfile
from unittest.mock import patch

SCRIPT=Path(__file__).with_name('package_windows.py')
spec=importlib.util.spec_from_file_location('packaging',SCRIPT);packaging=importlib.util.module_from_spec(spec);spec.loader.exec_module(packaging)
NS={'w':packaging.WIX}
ROWS=[{'package':'hello-window','binary':'hello-window.exe','assembly_identity':'OpenApp.Examples.hello-window','proposed_installer_AUMID':'OpenApp.Examples.hello-window'},
      {'package':'todo','binary':'todo.exe','assembly_identity':'OpenApp.Examples.todo','proposed_installer_AUMID':'com.openapp.todo'}]

def receipt():return {'receipt_schema_version':3,'package':'hello-window','binary_sha256':'a'*64,'build_exit':0,'source_dirty':False,
    'test_support':False,'task_only_App_seam':False,'task_only_renderer_observer_seam':False,
    'normal_feature_evidence':{'actual_normal_feature_graph_verified':True,'actual_profile_test':False},
    'source_input_snapshot_before_after_equal':True,'source_commit':'b'*40,'tested_source_commit':'b'*40}

class PackagingControls(unittest.TestCase):
    def test_installer_architecture_from_actual_PE_machine(self):
        for machine,name in ((0x14c,'x86'),(0x8664,'x64'),(0xaa64,'arm64')):self.assertEqual(packaging.architecture(machine),name)
        with self.assertRaises(ValueError):packaging.architecture(0)
    def test_ordinary_receipt_positive_and_guard_failures(self):
        self.assertEqual(packaging.ordinary_receipt(receipt(),'hello-window','a'*64),'b'*40)
        for key,value in [('receipt_schema_version',2),('package','wrong'),('binary_sha256','c'*64),('build_exit',1),('source_dirty',True),
            ('test_support',True),('task_only_App_seam',True),('task_only_renderer_observer_seam',True),('source_input_snapshot_before_after_equal',False),('tested_source_commit','c'*40)]:
            with self.subTest(key=key):
                bad=receipt();bad[key]=value
                with self.assertRaises(ValueError):packaging.ordinary_receipt(bad,'hello-window','a'*64)
        for key in ('actual_normal_feature_graph_verified','actual_profile_test'):
            bad=receipt();bad['normal_feature_evidence'][key]=key=='actual_profile_test'
            with self.assertRaises(ValueError):packaging.ordinary_receipt(bad,'hello-window','a'*64)
    def test_known_identity_todo_and_unsafe_or_duplicate_rejection(self):
        self.assertEqual(packaging.identity(ROWS,'todo')['proposed_installer_AUMID'],'com.openapp.todo')
        for name in ('../escape','x/y','unknown','Hello-Window'):
            with self.assertRaises(ValueError):packaging.identity(ROWS,name)
        with self.assertRaises(ValueError):packaging.identity(ROWS+[ROWS[0]],'hello-window')
        bad=copy.deepcopy(ROWS);bad[0]['binary']='../foreign.exe'
        with self.assertRaises(ValueError):packaging.identity(bad,'hello-window')
    def test_installer_scope_shortcut_identity_and_no_custom_actions(self):
        row=ROWS[0];xml=packaging.wix_source(row,'0.1.0','hello-window.exe','openapp.ico',row['proposed_installer_AUMID'],'x64')
        root=ET.fromstring(xml);product=root.find('w:Package',NS)
        self.assertEqual(product.attrib['Scope'],'perUser')
        shortcuts=root.findall('.//w:ShortcutProperty',NS)
        self.assertEqual([s.attrib for s in shortcuts],[{'Key':'System.AppUserModel.ID','Value':'OpenApp.Examples.hello-window'}])
        self.assertIsNotNone(root.find('.//w:StandardDirectory[@Id="LocalAppDataFolder"]',NS))
        self.assertEqual(root.findall('.//w:CustomAction',NS),[])
        self.assertTrue(all(row.attrib['Root']=='HKCU' for row in root.findall('.//w:RegistryValue',NS)))
        removals=root.findall('.//w:RemoveFolder',NS)
        self.assertEqual([r.attrib['Directory'] for r in removals],['ApplicationProgramsFolder'])
        self.assertEqual({r.attrib['Source'] for r in root.findall('.//w:File',NS)},{'hello-window.exe','LICENSE.txt'})
    def test_stable_upgrade_id_changes_only_with_package(self):
        def code(row,version):return ET.fromstring(packaging.wix_source(row,version,row['binary'],'openapp.ico',row['proposed_installer_AUMID'],'x64')).find('w:Package',NS).attrib['UpgradeCode']
        self.assertEqual(code(ROWS[0],'0.1.0'),code(ROWS[0],'0.2.0'))
        self.assertNotEqual(code(ROWS[0],'0.1.0'),code(ROWS[1],'0.1.0'))
    def test_runtime_identity_version_and_payload_path_failures(self):
        with self.assertRaises(ValueError):packaging.wix_source(ROWS[0],'0.1.0','hello-window.exe','openapp.ico','foreign.id','x64')
        for version in ('0.1.0-beta','0.1','999.1.0','0.1.65536'):
            with self.assertRaises(ValueError):packaging.wix_source(ROWS[0],version,'hello-window.exe','openapp.ico',ROWS[0]['proposed_installer_AUMID'],'x64')
        for path in ('../foreign.exe','x/y.exe','x\\y.exe'):
            with self.assertRaises(ValueError):packaging.wix_source(ROWS[0],'0.1.0',path,'openapp.ico',ROWS[0]['proposed_installer_AUMID'],'x64')
    def test_architecture_specific_components_and_stable_upgrade_ownership(self):
        roots=[ET.fromstring(packaging.wix_source(ROWS[0],'0.1.0','hello-window.exe','openapp.ico',ROWS[0]['proposed_installer_AUMID'],arch)) for arch in ('x86','x64','arm64')]
        self.assertEqual(len({root.find('w:Package',NS).attrib['UpgradeCode'] for root in roots}),1)
        guid_sets=[{r.attrib['Guid'] for r in root.findall('.//w:Component',NS)} for root in roots]
        self.assertTrue(all(not left.intersection(right) for index,left in enumerate(guid_sets) for right in guid_sets[index+1:]))
        with self.assertRaises(ValueError):packaging.wix_source(ROWS[0],'0.1.0','hello-window.exe','openapp.ico',ROWS[0]['proposed_installer_AUMID'],'unknown')
    def test_unsigned_zip_deterministic_and_exact_file_binding(self):
        files={'hello-window.exe':b'fixture-only','LICENSE.txt':b'license','package-manifest.json':b'{}'}
        first=packaging.archive_bytes(files);self.assertEqual(first,packaging.archive_bytes(files))
        with zipfile.ZipFile(io.BytesIO(first)) as archive:
            self.assertEqual(set(archive.namelist()),set(files))
            for name,value in files.items():self.assertEqual(archive.read(name),value)
        for name in ('../escape','dir/file','dir\\file','..'):
            with self.assertRaises(ValueError):packaging.archive_bytes({name:b'x'})

class CapturedStagingControls(unittest.TestCase):
    def scenario(self,root,inspect):
        assets=root/'packaging/windows';assets.mkdir(parents=True)
        (assets/'identities.json').write_text(json.dumps({'applications':ROWS}),encoding='utf-8')
        (assets/'icon-provenance.json').write_text(json.dumps({'ico_sha256':packaging.digest(b'icon')}),encoding='utf-8')
        (assets/'openapp.ico').write_bytes(b'icon');(root/'LICENSE').write_bytes(b'license')
        binary=root/'input.exe';binary.write_bytes(b'captured-A')
        evidence=receipt();evidence['binary_sha256']=packaging.digest(binary.read_bytes())
        receipt_path=root/'receipt.json';receipt_path.write_bytes(json.dumps(evidence).encode())
        out=root/'stage'
        arguments=['package','--binary',str(binary),'--package','hello-window','--version','0.1.0','--build-receipt',str(receipt_path),'--receipt-sha256',packaging.digest(receipt_path.read_bytes()),'--debug-info','false','--output',str(out),'--installer-source','--runtime-app-id',ROWS[0]['proposed_installer_AUMID']]
        verifier=types.SimpleNamespace(inspect_bytes=inspect,validate=lambda *args:[])
        return binary,out,arguments,verifier
    def temporary(self):return tempfile.TemporaryDirectory(prefix='pkg-inert-',dir=SCRIPT.parent)
    def call(self,root,arguments,verifier):
        with patch.object(packaging,'ROOT',root),patch.object(packaging,'load_verifier',return_value=verifier),patch.object(sys,'argv',arguments),patch('sys.stdout',new=io.StringIO()):packaging.main()
    def test_mismatched_validated_report_rejected_before_output(self):
        with self.temporary() as directory:
            root=Path(directory);binary,out,args,verifier=self.scenario(root,lambda raw:{'sha256':packaging.digest(b'changed-B'),'bytes':len(raw),'machine':0x8664})
            with self.assertRaisesRegex(ValueError,'captured payload'):self.call(root,args,verifier)
            self.assertFalse(out.exists())
    def test_changed_source_file_does_not_change_captured_validated_staged_bytes(self):
        with self.temporary() as directory:
            root=Path(directory)
            def inspect(raw):
                self.assertEqual(raw,b'captured-A');(root/'input.exe').write_bytes(b'changed-B')
                return {'sha256':packaging.digest(raw),'bytes':len(raw),'machine':0x8664}
            binary,out,args,verifier=self.scenario(root,inspect);self.call(root,args,verifier)
            self.assertEqual(binary.read_bytes(),b'changed-B');self.assertEqual((out/'hello-window.exe').read_bytes(),b'captured-A')
            evidence=json.loads((out/'stage-review.json').read_bytes())
            self.assertEqual(set(evidence['files']),{'hello-window.exe','LICENSE.txt','package-manifest.json','openapp.ico','package.wxs'})
            for name,entry in evidence['files'].items():self.assertEqual(packaging.digest((out/name).read_bytes()),entry['sha256'])
    def test_wrong_or_missing_icon_leaves_no_partial_stage(self):
        for missing in (False,True):
            with self.subTest(missing=missing),self.temporary() as directory:
                root=Path(directory);binary,out,args,verifier=self.scenario(root,lambda raw:{'sha256':packaging.digest(raw),'bytes':len(raw),'machine':0x8664})
                icon=root/'packaging/windows/openapp.ico'
                if missing:icon.unlink()
                else:icon.write_bytes(b'unrelated-artwork')
                with self.assertRaises((ValueError,FileNotFoundError)):self.call(root,args,verifier)
                self.assertFalse(out.exists())
    def test_bytes_parser_and_path_parser_have_identical_bound_reports(self):
        spec=importlib.util.spec_from_file_location('resource_snapshot',SCRIPT.with_name('inspect_windows_resources.py'));reader=importlib.util.module_from_spec(spec);spec.loader.exec_module(reader)
        raw=bytearray(328);raw[:2]=b'MZ';struct.pack_into('<I',raw,60,64);raw[64:68]=b'PE\0\0';struct.pack_into('<HH',raw,68,0x8664,0);struct.pack_into('<H',raw,84,240);struct.pack_into('<H',raw,88,0x20b);struct.pack_into('<H',raw,156,2)
        with self.temporary() as directory:
            path=Path(directory)/'minimal.fixture';path.write_bytes(raw)
            self.assertEqual(reader.inspect(path),reader.inspect_bytes(bytes(raw)))
            with self.assertRaises(TypeError):reader.inspect_bytes(raw)

if __name__=='__main__':unittest.main(verbosity=2)
