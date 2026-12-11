"""Standard-library resource semantics controls; no compiler, GUI, or binary execution."""
from pathlib import Path
import copy,hashlib,importlib.util,json,struct,unittest,zlib

ROOT=Path(__file__).resolve().parents[1]
spec=importlib.util.spec_from_file_location('resources',ROOT/'scripts/inspect_windows_resources.py')
resources=importlib.util.module_from_spec(spec);spec.loader.exec_module(resources)

def block(name,value=b'',children=b'',kind=1):
    key=name.encode('utf-16le')+b'\0\0';prefix=struct.pack('<HHH',0,len(value)//2 if kind else len(value),kind)+key
    prefix+=bytes((-len(prefix))%4);raw=prefix+value;raw+=bytes((-len(raw))%4);raw+=children
    return struct.pack('<H',len(raw))+raw[2:]

def fixture(debug=False):
    manifest=(ROOT/'packaging/windows/openapp.manifest').read_bytes().replace(b'@ASSEMBLY_NAME@',b'OpenApp.Examples.widget-showcase').replace(b'@ASSEMBLY_VERSION@',b'0.1.0.0')
    strings=b''
    for key,value in {'FileDescription':'OpenApp widget-showcase','FileVersion':'0.1.0','ProductVersion':'0.1.0','ProductName':'OpenApp Examples','InternalName':'widget-showcase','OriginalFilename':'widget-showcase.exe'}.items():
        child=block(key,(value+'\0').encode('utf-16le'));strings+=child+bytes((-len(child))%4)
    fixed=struct.pack('<13I',0xfeef04bd,0x10000,1,0,1,0,0x3f,int(debug),0x40004,1,0,0,0)
    version=block('VS_VERSION_INFO',fixed,block('StringFileInfo',children=block('040904b0',children=strings)),kind=0)
    ico=(ROOT/'packaging/windows/openapp.ico').read_bytes();reserved,kind,count=struct.unpack_from('<HHH',ico)
    assert (reserved,kind,count)==(0,1,7)
    group=struct.pack('<HHH',0,1,7);icons=[]
    for index in range(count):
        width,height,colors,reserved,planes,bits,length,offset=struct.unpack_from('<BBBBHHII',ico,6+16*index)
        blob=ico[offset:offset+length];group+=struct.pack('<BBBBHHIH',width,height,colors,reserved,planes,bits,length,index+1)
        icons.append({'type':3,'id':index+1,'data':blob})
    return {'subsystem':3,'resources':[{'type':24,'id':1,'data':manifest},{'type':16,'id':1,'data':version},{'type':14,'id':1,'data':group}]+icons}

class ResourceControls(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.provenance=json.loads((ROOT/'packaging/windows/icon-provenance.json').read_text(encoding='utf-8'))
        assert hashlib.sha256((ROOT/'packaging/windows/openapp.ico').read_bytes()).hexdigest()==cls.provenance['ico_sha256']
    def check(self,report,debug=False):return resources.validate(report,'widget-showcase','0.1.0',3,self.provenance,debug)
    def test_complete_asset_policy_version(self):self.assertEqual(self.check(fixture()),[])
    def test_debug_flag_matches_explicit_Cargo_input(self):
        self.assertEqual(self.check(fixture(True),True),[])
        self.assertIn('version debug flags/mask mismatch',self.check(fixture(True),False))
    def test_required_manifest_schema_and_policies(self):
        pairs=[(b'PerMonitorV2',b'system'),(b'true/pm',b'true'),(b'level="asInvoker"',b'level="requireAdministrator"'),(b'uiAccess="false"',b'uiAccess="true"'),(b'<longPathAware',b'<otherSetting'),(b'8e0f7a12',b'8e0f7a13'),(b'OpenApp.Examples.widget-showcase',b'OpenApp.Examples.wrong'),(b'version="0.1.0.0"',b'version="0.1.0"'),(b'type="win32"',b'type="Win32"')]
        for before,after in pairs:
            with self.subTest(before=before):
                report=fixture();report['resources'][0]['data']=report['resources'][0]['data'].replace(before,after)
                if before==b'<longPathAware':report['resources'][0]['data']=report['resources'][0]['data'].replace(b'</longPathAware>',b'</otherSetting>')
                self.assertTrue(self.check(report))
        for action in ('remove','duplicate','move'):
            with self.subTest(action=action):
                report=fixture();raw=report['resources'][0]['data'];start=raw.index(b'  <assemblyIdentity');end=raw.index(b'/>',start)+2;identity=raw[start:end]
                if action=='remove':raw=raw[:start]+raw[end:]
                elif action=='duplicate':raw=raw[:end]+identity+raw[end:]
                else:raw=raw[:start]+raw[end:];raw=raw.replace(b'</assembly>',identity+b'</assembly>')
                report['resources'][0]['data']=raw;self.assertTrue(self.check(report))
    def test_wrong_same_size_icon_artwork_rejected(self):
        # A valid solid-red PNG with the same dimensions; all CRCs are correct.
        def chunk(kind,data):return struct.pack('>I',len(data))+kind+data+struct.pack('>I',zlib.crc32(kind+data))
        blob=b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',16,16,8,6,0,0,0))+chunk(b'IDAT',zlib.compress((b'\0'+b'\xff\0\0\xff'*16)*16))+chunk(b'IEND',b'')
        report=fixture();report['resources'][3]['data']=blob
        group=bytearray(report['resources'][2]['data']);struct.pack_into('<I',group,14,len(blob));report['resources'][2]['data']=bytes(group)
        self.assertTrue(any('artwork provenance' in failure for failure in self.check(report)))
    def test_wrong_icon_shape_or_group_metadata_rejected(self):
        for byte_index in (6,9,10,12):
            with self.subTest(byte_index=byte_index):
                report=fixture();blob=bytearray(report['resources'][2]['data']);blob[byte_index]^=1
                report['resources'][2]['data']=bytes(blob);self.assertTrue(self.check(report))
        report=fixture();blob=bytearray(report['resources'][3]['data']);blob[19]^=1;report['resources'][3]['data']=bytes(blob)
        self.assertTrue(any('dimension mismatch' in failure for failure in self.check(report)))
    def test_version_fields_and_description_rejected(self):
        for before,after in [(struct.pack('<I',0xfeef04bd),b'BAD!'),(struct.pack('<II',1,0),struct.pack('<II',2,0)),('OpenApp widget-showcase'.encode('utf-16le'),'WrongXX widget-showcase'.encode('utf-16le'))]:
            with self.subTest(before=before):
                report=fixture();report['resources'][1]['data']=report['resources'][1]['data'].replace(before,after,1);self.assertTrue(self.check(report))
    def test_missing_duplicate_or_wrong_subsystem_rejected(self):
        for index in (0,1,2,3):
            report=fixture();report['resources'].pop(index);self.assertTrue(self.check(report))
        report=fixture();report['resources'].append(copy.deepcopy(report['resources'][0]));self.assertTrue(self.check(report))
        report=fixture();report['subsystem']=2;self.assertTrue(self.check(report))
    def test_missing_provenance_or_debug_expectation_rejected(self):
        self.assertTrue(resources.validate(fixture(),'widget-showcase','0.1.0',3))

if __name__=='__main__':unittest.main(verbosity=2)
