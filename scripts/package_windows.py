"""Assemble a reviewed unsigned ZIP and WiX source; never installs or signs."""
from pathlib import Path
import argparse,hashlib,importlib.util,json,re,uuid,xml.etree.ElementTree as ET,zipfile

ROOT=Path(__file__).resolve().parents[1]
WIX='http://wixtoolset.org/schemas/v4/wxs'

def digest(raw):return hashlib.sha256(raw).hexdigest()

def architecture(machine):
    names={0x14c:'x86',0x8664:'x64',0xaa64:'arm64'}
    if machine not in names:raise ValueError('unsupported PE installer architecture')
    return names[machine]

def identity(rows,package):
    if not re.fullmatch(r'[a-z0-9]+(?:-[a-z0-9]+)*',package):raise ValueError('unsafe package identifier')
    matches=[row for row in rows if row['package']==package]
    if len(matches)!=1:raise ValueError('unknown or duplicate package identity')
    row=matches[0];app_id=row['proposed_installer_AUMID']
    if row['binary']!=package+'.exe' or len(app_id)>128 or not re.fullmatch(r'[A-Za-z0-9.-]+',app_id):raise ValueError('invalid binary or stable installer AUMID')
    return row

def ordinary_receipt(receipt,package,binary_sha256):
    if receipt.get('receipt_schema_version')!=3 or receipt.get('package')!=package or receipt.get('binary_sha256')!=binary_sha256:raise ValueError('ordinary build receipt/package/binary mismatch')
    if receipt.get('build_exit')!=0 or receipt.get('source_dirty') is not False:raise ValueError('ordinary build failed or source dirty')
    for key in ('test_support','task_only_App_seam','task_only_renderer_observer_seam'):
        if receipt.get(key) is not False:raise ValueError('missing or enabled ordinary guard '+key)
    if receipt.get('normal_feature_evidence',{}).get('actual_normal_feature_graph_verified') is not True:raise ValueError('normal compiler feature evidence required')
    if receipt.get('normal_feature_evidence',{}).get('actual_profile_test') is not False:raise ValueError('ordinary binary must not be a libtest artifact')
    if receipt.get('source_input_snapshot_before_after_equal') is not True:raise ValueError('source changed during build')
    commit=receipt.get('source_commit','')
    if not re.fullmatch(r'[0-9a-f]{40}',commit) or receipt.get('tested_source_commit')!=commit:raise ValueError('tested code commit mismatch')
    return commit

def wix_source(row,version,binary_name,icon_name,runtime_app_id,arch):
    if arch not in ('x86','x64','arm64'):raise ValueError('unsupported component architecture')
    if runtime_app_id!=row['proposed_installer_AUMID']:raise ValueError('runtime/notifier AUMID must match installer shortcut')
    parts=version.split('.')
    if len(parts)!=3 or not all(p.isdigit() for p in parts) or any(int(p)>limit for p,limit in zip(parts,[255,255,65535])):raise ValueError('MSI product version must fit three numeric fields')
    for name in (binary_name,icon_name):
        if Path(name).name!=name or '/' in name or '\\' in name:raise ValueError('payload filenames must stay in staging directory')
    package=row['package']
    def stable(kind):return str(uuid.uuid5(uuid.NAMESPACE_DNS,'openapp.examples.'+package+'.'+kind)).upper()
    ET.register_namespace('',WIX)
    def child(parent,tag,**attributes):return ET.SubElement(parent,'{'+WIX+'}'+tag,attributes)
    root=ET.Element('{'+WIX+'}Wix')
    product=child(root,'Package',Name='OpenApp '+package,Manufacturer='OpenApp',Version=version,UpgradeCode=stable('upgrade'),Scope='perUser',InstallerVersion='500')
    child(product,'MajorUpgrade',DowngradeErrorMessage='A newer OpenApp example is already installed.')
    child(product,'MediaTemplate',EmbedCab='yes')
    child(product,'Icon',Id='OpenAppIcon',SourceFile=icon_name)
    child(product,'Property',Id='ARPPRODUCTICON',Value='OpenAppIcon')
    local=child(product,'StandardDirectory',Id='LocalAppDataFolder')
    company=child(local,'Directory',Id='OpenAppLocal',Name='OpenApp')
    examples=child(company,'Directory',Id='ExamplesLocal',Name='Examples')
    install=child(examples,'Directory',Id='INSTALLFOLDER',Name=package)
    component=child(install,'Component',Id='ApplicationPayload',Guid=stable('binary.'+arch))
    child(component,'File',Id='ApplicationBinary',Source=binary_name)
    child(component,'File',Id='ApplicationLicense',Source='LICENSE.txt')
    child(component,'RegistryValue',Root='HKCU',Key='Software\\OpenApp\\Examples\\'+package,Name='Executable',Type='string',Value='[#ApplicationBinary]',KeyPath='yes')
    menus=child(product,'StandardDirectory',Id='ProgramMenuFolder')
    menu_company=child(menus,'Directory',Id='OpenAppPrograms',Name='OpenApp')
    menu=child(menu_company,'Directory',Id='ApplicationProgramsFolder',Name=package)
    shortcut_component=child(menu,'Component',Id='ApplicationShortcut',Guid=stable('shortcut.'+arch))
    shortcut=child(shortcut_component,'Shortcut',Id='ApplicationStartShortcut',Name='OpenApp '+package,Target='[#ApplicationBinary]',WorkingDirectory='INSTALLFOLDER',Icon='OpenAppIcon')
    child(shortcut,'ShortcutProperty',Key='System.AppUserModel.ID',Value=runtime_app_id)
    child(shortcut_component,'RemoveFolder',Id='RemoveOwnProgramsFolder',Directory='ApplicationProgramsFolder',On='uninstall')
    child(shortcut_component,'RegistryValue',Root='HKCU',Key='Software\\OpenApp\\Examples\\'+package,Name='ShortcutInstalled',Type='integer',Value='1',KeyPath='yes')
    feature=child(product,'Feature',Id='Complete',Title='OpenApp example',Level='1')
    child(feature,'ComponentRef',Id='ApplicationPayload');child(feature,'ComponentRef',Id='ApplicationShortcut')
    ET.indent(root)
    return ET.tostring(root,encoding='utf-8',xml_declaration=True)

def archive_bytes(files):
    import io
    output=io.BytesIO()
    with zipfile.ZipFile(output,'w',zipfile.ZIP_DEFLATED) as bundle:
        for name,data in sorted(files.items()):
            if Path(name).name!=name or name in ('.','..') or '/' in name or '\\' in name:raise ValueError('unsafe archive entry')
            info=zipfile.ZipInfo(name,(1980,1,1,0,0,0));info.compress_type=zipfile.ZIP_DEFLATED;info.external_attr=0o100644<<16
            bundle.writestr(info,data)
    return output.getvalue()

def load_verifier():
    spec=importlib.util.spec_from_file_location('resource_verifier',ROOT/'scripts/inspect_windows_resources.py')
    verifier=importlib.util.module_from_spec(spec);spec.loader.exec_module(verifier)
    return verifier

def main():
    parser=argparse.ArgumentParser();parser.add_argument('--binary',required=True);parser.add_argument('--package',required=True);parser.add_argument('--version',required=True)
    parser.add_argument('--build-receipt',required=True);parser.add_argument('--receipt-sha256',required=True);parser.add_argument('--debug-info',choices=['true','false'],required=True)
    parser.add_argument('--output',required=True);parser.add_argument('--installer-source',action='store_true');parser.add_argument('--runtime-app-id')
    args=parser.parse_args();out=Path(args.output).resolve()
    if out.exists():raise ValueError('output must be new; no replacement of an existing package directory')
    raw=Path(args.binary).read_bytes();receipt_raw=Path(args.build_receipt).read_bytes()
    if digest(receipt_raw)!=args.receipt_sha256:raise ValueError('pinned ordinary build receipt changed')
    receipt=json.loads(receipt_raw.decode('utf-8-sig'));commit=ordinary_receipt(receipt,args.package,digest(raw))
    metadata_raw=(ROOT/'packaging/windows/identities.json').read_bytes()
    metadata=json.loads(metadata_raw.decode('utf-8-sig'));row=identity(metadata['applications'],args.package)
    verifier=load_verifier()
    # The parser sees exactly the immutable bytes that the receipt binds and the ZIP stages.
    report=verifier.inspect_bytes(raw)
    if report.get('sha256')!=digest(raw) or report.get('bytes')!=len(raw):raise ValueError('resource report is not bound to captured payload')
    provenance_raw=(ROOT/'packaging/windows/icon-provenance.json').read_bytes()
    provenance=json.loads(provenance_raw.decode('utf-8-sig'))
    icon_raw=(ROOT/'packaging/windows/openapp.ico').read_bytes()
    if digest(icon_raw)!=provenance.get('ico_sha256'):raise ValueError('shortcut icon differs from reviewed artwork provenance')
    license_raw=(ROOT/'LICENSE').read_bytes()
    failures=verifier.validate(report,args.package,args.version,2,provenance,args.debug_info=='true')
    if failures:raise ValueError('release PE resources failed validation: '+repr(failures))
    actual_architecture=architecture(report['machine'])
    installer=wix_source(row,args.version,row['binary'],'openapp.ico',args.runtime_app_id,actual_architecture) if args.installer_source else None
    manifest={'schema_version':1,'package':args.package,'version':args.version,'source_commit':commit,'build_receipt_sha256':args.receipt_sha256,
        'binary_sha256':digest(raw),'architecture':actual_architecture,'PE_machine':report['machine'],'proposed_installer_AUMID':row['proposed_installer_AUMID'],'SxS_identity':row['assembly_identity'],
        'installer_source_generated':bool(installer),'MSI_built':False,'installed':False,'signed':False,
        'runtime_app_id_confirmation':args.runtime_app_id if installer else None,'runtime_binding_NOT_inferred_from_confirmation':True,
        'identity_metadata_sha256':digest(metadata_raw),'icon_provenance_sha256':digest(provenance_raw),'shortcut_icon_sha256':digest(icon_raw),
        'prerequisite_policy':'No prerequisite installation or download; validate imported runtime dependencies on the clean target host before deployment.'}
    files={row['binary']:raw,'LICENSE.txt':license_raw,'package-manifest.json':(json.dumps(manifest,sort_keys=True,indent=2)+'\n').encode()}
    zipped=archive_bytes(files)
    stage_files={**files,'openapp.ico':icon_raw}
    if installer:stage_files['package.wxs']=installer
    stage_receipt={'schema_version':1,'package':args.package,'architecture':actual_architecture,'installer_source_generated':bool(installer),
        'files':{name:{'sha256':digest(value),'bytes':len(value)} for name,value in stage_files.items()},
        'ownership':'Generated perUser WiX authoring; reviewed exact file hashes required before compiler invocation',
        'archive_sha256':digest(zipped),'installed':False,'signed':False}
    stage_receipt_raw=(json.dumps(stage_receipt,sort_keys=True,indent=2)+'\n').encode()
    # All input and resource validation precedes the first output write.
    out.mkdir(parents=True)
    for name,data in stage_files.items():(out/name).write_bytes(data)
    (out/'stage-review.json').write_bytes(stage_receipt_raw)
    archive=out/(args.package+'-'+args.version+'-windows-unsigned.zip');archive.write_bytes(zipped)
    print(json.dumps({'archive':str(archive),'sha256':digest(zipped),'installer_source':str(out/'package.wxs') if installer else None,
        'stage_review_receipt':str(out/'stage-review.json'),'stage_review_sha256':digest(stage_receipt_raw),'signed':False,'installed':False}))

if __name__=='__main__':main()
