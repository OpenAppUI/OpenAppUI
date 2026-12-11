"""Read-only PE resource validation. Never loads or executes the target binary."""
from pathlib import Path
import argparse,hashlib,json,struct,xml.etree.ElementTree as ET

def unpack(fmt,raw,offset):
    size=struct.calcsize(fmt)
    if offset<0 or offset+size>len(raw):raise ValueError('truncated PE field')
    return struct.unpack_from(fmt,raw,offset)

def inspect(path):
    return inspect_bytes(Path(path).read_bytes())

def inspect_bytes(raw):
    if type(raw) is not bytes:raise TypeError('PE inspection requires an immutable byte snapshot')
    if raw[:2]!=b'MZ':raise ValueError('missing DOS header')
    pe=unpack('<I',raw,60)[0]
    if raw[pe:pe+4]!=b'PE\0\0':raise ValueError('missing PE signature')
    machine,sections=unpack('<HH',raw,pe+4);optional_size=unpack('<H',raw,pe+20)[0]
    opt=pe+24;magic=unpack('<H',raw,opt)[0]
    if magic not in (0x10b,0x20b):raise ValueError('unsupported optional header')
    directory=96 if magic==0x10b else 112
    if optional_size<directory+24:raise ValueError('short optional header resource table')
    subsystem=unpack('<H',raw,opt+68)[0];rva,size=unpack('<II',raw,opt+directory+16)
    table=[]
    for index in range(sections):
        at=opt+optional_size+40*index
        virtual_size,virtual_address,raw_size,raw_offset=unpack('<IIII',raw,at+8)
        table.append((virtual_address,raw_size,raw_offset))
    def offset(address,length):
        matches=[file_at+address-va for va,available,file_at in table if va<=address and address+length<=va+available]
        if len(matches)!=1 or matches[0]+length>len(raw):raise ValueError('unmapped or ambiguous resource RVA')
        return matches[0]
    resources=[]
    if rva and size:
        base=offset(rva,size);visited=set()
        def resource_at(relative,length):
            if relative<0 or relative+length>size:raise ValueError('resource table pointer outside directory')
            return base+relative
        def walk(relative,keys):
            if len(keys)>2 or relative in visited:raise ValueError('cyclic or overdeep resource tree')
            visited.add(relative);at=resource_at(relative,16)
            named,ids=unpack('<HH',raw,at+12);count=named+ids
            if count>4096:raise ValueError('oversized resource directory')
            resource_at(relative+16,count*8)
            for index in range(count):
                name,target=unpack('<II',raw,at+16+index*8)
                if name&0x80000000:
                    name_at=name&0x7fffffff;length=unpack('<H',raw,resource_at(name_at,2))[0]
                    key=raw[resource_at(name_at+2,length*2):resource_at(name_at+2,length*2)+length*2].decode('utf-16le')
                else:key=name
                chain=keys+[key]
                if target&0x80000000:walk(target&0x7fffffff,chain)
                else:
                    if len(chain)!=3:raise ValueError('resource leaf not type/name/language')
                    value_rva,length,codepage,_=unpack('<IIII',raw,resource_at(target,16))
                    value_at=offset(value_rva,length);data=raw[value_at:value_at+length]
                    resources.append({'type':chain[0],'id':chain[1],'language':chain[2],'codepage':codepage,'bytes':len(data),'sha256':hashlib.sha256(data).hexdigest(),'data':data})
        walk(0,[])
    return {'sha256':hashlib.sha256(raw).hexdigest(),'bytes':len(raw),'machine':machine,'subsystem':subsystem,'resources':resources}

def manifest_fields(raw):
    root=ET.fromstring(raw)
    namespace='{urn:schemas-microsoft-com:asm.v1}'
    identities=list(root.iter(namespace+'assemblyIdentity'))
    if root.tag!=namespace+'assembly' or root.attrib.get('manifestVersion')!='1.0':raise ValueError('invalid assembly root')
    if len(identities)!=1 or not len(root) or root[0] is not identities[0]:raise ValueError('required first assemblyIdentity missing or duplicate')
    identity=dict(identities[0].attrib)
    parts=identity.get('version','').split('.')
    if identity.get('type')!='win32' or not identity.get('name') or len(parts)!=4 or not all(p.isascii() and p.isdigit() and int(p)<=65535 for p in parts):raise ValueError('invalid assemblyIdentity type/name/version')
    def text(tag):
        values=[node.text.strip() if node.text else '' for node in root.iter(tag)]
        if len(values)!=1:raise ValueError('manifest missing or duplicate '+tag)
        return values[0]
    dpi=text('{http://schemas.microsoft.com/SMI/2016/WindowsSettings}dpiAwareness')
    legacy=text('{http://schemas.microsoft.com/SMI/2005/WindowsSettings}dpiAware')
    long_path=text('{http://schemas.microsoft.com/SMI/2016/WindowsSettings}longPathAware')
    levels=list(root.iter('{urn:schemas-microsoft-com:asm.v3}requestedExecutionLevel'))
    if len(levels)!=1:raise ValueError('manifest execution level missing or duplicate')
    supported=list(root.iter('{urn:schemas-microsoft-com:compatibility.v1}supportedOS'))
    if len(supported)!=1:raise ValueError('supportedOS missing or duplicate')
    return {'assemblyIdentity':identity,'dpiAwareness':dpi,'dpiAware':legacy,'longPathAware':long_path,'requestedExecutionLevel':dict(levels[0].attrib),'supportedOS':dict(supported[0].attrib)}

def version_fields(raw):
    length,value_length,kind=unpack('<HHH',raw,0)
    if length>len(raw) or length<6:raise ValueError('invalid VERSIONINFO length')
    index=6
    while unpack('<H',raw,index)[0]:index+=2
    key=raw[6:index].decode('utf-16le');value_at=(index+2+3)&~3
    if key!='VS_VERSION_INFO' or kind!=0 or value_length!=52:raise ValueError('invalid VS_VERSION_INFO root')
    values=unpack('<13I',raw,value_at)
    if values[0]!=0xfeef04bd or value_at+52>length:raise ValueError('invalid fixed version info')
    strings={}
    def children(start,end):
        at=(start+3)&~3
        while at+6<=end:
            total,value_len,value_type=unpack('<HHH',raw,at)
            if not total:break
            finish=at+total
            if finish>end:raise ValueError('VERSIONINFO child outside parent')
            key_end=at+6
            while key_end+2<=finish and unpack('<H',raw,key_end)[0]:key_end+=2
            if key_end+2>finish:raise ValueError('unterminated version key')
            name=raw[at+6:key_end].decode('utf-16le');value_start=(key_end+2+3)&~3
            byte_count=value_len*(2 if value_type==1 else 1)
            if value_start+byte_count>finish:raise ValueError('version value outside child')
            if value_type==1 and value_len:
                value=raw[value_start:value_start+byte_count].decode('utf-16le').rstrip('\0')
                if name in strings:raise ValueError('duplicate version string '+name)
                strings[name]=value
            children(value_start+byte_count,finish)
            at=(finish+3)&~3
    children(value_at+52,length)
    def parts(ms,ls):return [ms>>16,ms&65535,ls>>16,ls&65535]
    return {'file_version':parts(values[2],values[3]),'product_version':parts(values[4],values[5]),'flags_mask':values[6],'flags':values[7],'file_os':values[8],'file_type':values[9],'strings':strings}

def validate(report,package,version,subsystem,provenance=None,debug_info=None):
    failures=[]
    if provenance is None:failures.append('expected icon provenance required')
    if type(debug_info) is not bool:failures.append('explicit Cargo debug-info expectation required')
    if report['subsystem']!=subsystem:failures.append('wrong PE subsystem')
    def one(kind,identifier):
        found=[r for r in report['resources'] if r['type']==kind and r['id']==identifier]
        if len(found)!=1:raise ValueError('missing or duplicate resource '+str((kind,identifier)))
        return found[0]['data']
    try:
        fields=manifest_fields(one(24,1))
        assembly_version='.'.join(version.split('-',1)[0].split('+',1)[0].split('.')+['0'])
        if fields!={'assemblyIdentity':{'type':'win32','name':'OpenApp.Examples.'+package,'version':assembly_version},'dpiAwareness':'PerMonitorV2','dpiAware':'true/pm','longPathAware':'true','requestedExecutionLevel':{'level':'asInvoker','uiAccess':'false'},'supportedOS':{'Id':'{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}'}}:failures.append('manifest identity or policy mismatch')
    except (ValueError,ET.ParseError) as error:failures.append(str(error))
    try:
        values=version_fields(one(16,1));expected=[int(p) for p in version.split('-',1)[0].split('+',1)[0].split('.')]+[0]
        if values['file_version']!=expected or values['product_version']!=expected:failures.append('fixed Cargo version mismatch')
        if values['file_os']!=0x40004 or values['file_type']!=1:failures.append('wrong version OS/type')
        if values['flags_mask']!=0x3f or values['flags']!=int(bool(debug_info)):failures.append('version debug flags/mask mismatch')
        for name,expected_value in {'FileDescription':'OpenApp '+package,'FileVersion':version,'ProductVersion':version,'InternalName':package,'OriginalFilename':package+'.exe','ProductName':'OpenApp Examples'}.items():
            if values['strings'].get(name)!=expected_value:failures.append('version string mismatch '+name)
    except ValueError as error:failures.append(str(error))
    try:
        group=one(14,1);reserved,kind,count=unpack('<HHH',group,0)
        if (reserved,kind,count)!=(0,1,7) or len(group)!=6+count*14:raise ValueError('icon group size/type/count mismatch')
        sizes=[]
        for index in range(count):
            width,height,colors,reserved,planes,bits,length,icon_id=unpack('<BBBBHHIH',group,6+index*14)
            if (colors,reserved,planes,bits)!=(0,0,1,32):raise ValueError('icon group color/reserved/plane/depth mismatch')
            blob=one(3,icon_id)
            if len(blob)!=length:raise ValueError('icon group payload length mismatch')
            if len(blob)<33 or blob[:8]!=b'\x89PNG\r\n\x1a\n' or blob[12:16]!=b'IHDR' or unpack('>I',blob,8)[0]!=13:raise ValueError('icon payload is not a supported PNG representation')
            if unpack('>II',blob,16)!=(width or 256,height or 256):raise ValueError('icon payload dimension mismatch')
            expected_hash=(provenance or {}).get('png_sha256',{}).get(str(width or 256))
            if hashlib.sha256(blob).hexdigest()!=expected_hash:raise ValueError('icon artwork provenance mismatch for '+str(width or 256))
            sizes.append(width or 256)
        if sorted(sizes)!=[16,24,32,48,64,128,256]:failures.append('icon sizes missing')
    except (ValueError,OSError) as error:failures.append(str(error))
    return failures

def main():
    parser=argparse.ArgumentParser();parser.add_argument('binary');parser.add_argument('--package');parser.add_argument('--version',default='0.1.0');parser.add_argument('--subsystem',type=int,default=3);parser.add_argument('--debug-info',choices=['true','false']);parser.add_argument('--provenance',default=str(Path(__file__).resolve().parents[1]/'packaging/windows/icon-provenance.json'))
    args=parser.parse_args();report=inspect(args.binary)
    for row in report['resources']:
        if row['type']==24:row['manifest_xml']=row['data'].decode('utf-8-sig')
        if row['type']==16:row['version']=version_fields(row['data'])
    if args.package and args.debug_info is None:parser.error('--debug-info true/false must match the actual Cargo DEBUG input')
    provenance=json.loads(Path(args.provenance).read_text(encoding='utf-8')) if args.package else None
    failures=validate(report,args.package,args.version,args.subsystem,provenance,args.debug_info=='true') if args.package else None
    for row in report['resources']:del row['data']
    print(json.dumps({'path':str(Path(args.binary).resolve()),'report':report,'validation_failures':failures},indent=2))
    if failures:raise SystemExit(1)

if __name__=='__main__':main()
