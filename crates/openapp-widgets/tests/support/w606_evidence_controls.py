import importlib.util,pathlib,tempfile,subprocess,json,os,sys
source=pathlib.Path(sys.argv[1]);spec=importlib.util.spec_from_file_location('evidence',source);module=importlib.util.module_from_spec(spec);spec.loader.exec_module(module)
with tempfile.TemporaryDirectory(prefix='w606-driver-') as folder:
 root=pathlib.Path(folder);repo=root/'repo';repo.mkdir()
 def git(*args):return subprocess.check_output(['git','-C',str(repo),*args],text=True).strip()
 git('init','--initial-branch=fixture');git('config','user.email','fixture@example.invalid');git('config','user.name','Fixture')
 file=repo/'capture.png';file.write_bytes(b'base');git('add','.');git('commit','-m','base');base=git('rev-parse','HEAD')
 file.write_bytes(b'tip');git('add','.');git('commit','-m','tip');tip=git('rev-parse','HEAD');original=file.read_bytes()
 command=[sys.executable,'-c','import os,pathlib;pathlib.Path(os.environ["OPENAPP_REFERENCE_OUTPUT"],"named.png").write_bytes(pathlib.Path("capture.png").read_bytes())']
 module.three_reference(repo,base,tip,root/'good',command)
 manifest=json.loads((root/'good/manifest.json').read_text());assert manifest['moves']==['named.png'];assert manifest['legs']['G1']==manifest['legs']['G2'];assert git('rev-parse','HEAD')==tip;assert file.read_bytes()==original;assert git('symbolic-ref','--short','HEAD')=='fixture';assert not git('status','--porcelain')
 failing=[sys.executable,'-c','import pathlib;pathlib.Path("capture.png").write_bytes(b"bad");raise SystemExit(7)']
 try:module.three_reference(repo,base,tip,root/'failed',failing)
 except Exception:pass
 else:raise AssertionError('capture failure was swallowed')
 assert git('rev-parse','HEAD')==tip;assert file.read_bytes()==original;assert not git('status','--porcelain')
 # Patch restoration checks exact bytes, timestamp and mode after command success/failure.
 patch=root/'named.patch';patch.write_bytes(b'diff --git a/capture.png b/capture.png\n--- a/capture.png\n+++ b/capture.png\n@@ -1 +1 @@\n-tip\n\\ No newline at end of file\n+changed\n\\ No newline at end of file\n')
 stat=file.stat()
 for fail in [False,True]:
  try:
   with module.restored_patch(repo,patch):
    assert file.read_bytes()==b'changed'
    if fail:raise RuntimeError('named command failed')
  except RuntimeError:
   assert fail
  assert file.read_bytes()==original;assert file.stat().st_mtime_ns==stat.st_mtime_ns;assert file.stat().st_mode==stat.st_mode
print('three-reference and exact patch restoration controls passed')
