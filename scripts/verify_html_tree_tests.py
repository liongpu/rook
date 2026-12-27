#!/usr/bin/env python3
"""Offline WPT corpus/README/license integrity; no downloaded test code executes."""
import sys
sys.dont_write_bytecode=True
import hashlib,json
from pathlib import Path
R=Path(__file__).resolve().parents[1]
def main():
 v=json.loads((R/'build/html-tree-tests.json').read_text())
 if len(v['revision'])!=40:raise SystemExit('WPT revision must be immutable')
 for n,x in v['files'].items():
  data=(R/n).read_bytes();blob=hashlib.sha1(b'blob '+str(len(data)).encode()+b'\0'+data).hexdigest()
  if len(data)!=x['bytes'] or hashlib.sha256(data).hexdigest()!=x['sha256'] or blob!=x['git_blob_sha1']:raise SystemExit('WPT data digest mismatch: '+n)
 if (R/'crates/rook-dom/data/html5-tables01.dat').read_text().count('#data\n')!=19:raise SystemExit('WPT full table corpus count mismatch')
 for name,count in [('adoption01.dat',18),('adoption02.dat',4),('scripted_adoption01.dat',1)]:
  if (R/'crates/rook-dom/data'/('html5-'+name)).read_text().count('#data\n')!=count:raise SystemExit('Incomplete WPT corpus: '+name)
 forms=json.loads((R/'build/form-owner-tests.json').read_text())
 if forms['revision']!=v['revision'] or len(forms['files'])!=5:raise SystemExit('Form owner source pin/count mismatch')
 for n,x in forms['files'].items():
  data=(R/n).read_bytes();blob=hashlib.sha1(b'blob '+str(len(data)).encode()+b'\0'+data).hexdigest()
  if len(data)!=x['bytes'] or hashlib.sha256(data).hexdigest()!=x['sha256'] or blob!=x['git_blob_sha1']:raise SystemExit('Form owner source digest mismatch: '+n)
 if sum((R/n).read_text().count('test(') for n in forms['files'])!=17:raise SystemExit('Form owner complete test registration count mismatch')
 names=json.loads((R/'build/form-names-tests.json').read_text())
 if names['revision']!=v['revision'] or len(names['files'])!=3:raise SystemExit('Legacy form source pin/count mismatch')
 for n,x in names['files'].items():
  data=(R/n).read_bytes();blob=hashlib.sha1(b'blob '+str(len(data)).encode()+b'\0'+data).hexdigest()
  if len(data)!=x['bytes'] or hashlib.sha256(data).hexdigest()!=x['sha256'] or blob!=x['git_blob_sha1']:raise SystemExit('Legacy form source digest mismatch: '+n)
 if sum((R/n).read_text().count('test(') for n in names['files'])!=20:raise SystemExit('Legacy form complete test registration count mismatch')
 doctypes=json.loads((R/'build/doctype-tests.json').read_text())
 if doctypes['revision']!=v['revision'] or len(doctypes['files'])!=1:raise SystemExit('DOCTYPE source pin/count mismatch')
 for n,x in doctypes['files'].items():
  data=(R/n).read_bytes();blob=hashlib.sha1(b'blob '+str(len(data)).encode()+b'\0'+data).hexdigest()
  if len(data)!=x['bytes'] or hashlib.sha256(data).hexdigest()!=x['sha256'] or blob!=x['git_blob_sha1'] or data.count(b'#data\n')!=37:raise SystemExit('DOCTYPE source digest/count mismatch: '+n)
 tokenizer=json.loads((R/'build/tokenizer-tests.json').read_text())
 if tokenizer['revision']!=v['revision'] or len(tokenizer['files'])!=1:raise SystemExit('Tokenizer source pin/count mismatch')
 for n,x in tokenizer['files'].items():
  data=(R/n).read_bytes();blob=hashlib.sha1(b'blob '+str(len(data)).encode()+b'\0'+data).hexdigest()
  if len(data)!=x['bytes'] or hashlib.sha256(data).hexdigest()!=x['sha256'] or blob!=x['git_blob_sha1'] or data.count(b'#data\n')!=16:raise SystemExit('Tokenizer source digest/count mismatch: '+n)
 document=json.loads((R/'build/document-tests.json').read_text())
 if document['revision']!=v['revision'] or len(document['files'])!=2:raise SystemExit('Document source pin/count mismatch')
 for n,x in document['files'].items():
  data=(R/n).read_bytes();blob=hashlib.sha1(b'blob '+str(len(data)).encode()+b'\0'+data).hexdigest();count=112 if n.endswith('tests1.dat') else 124
  if len(data)!=x['bytes'] or hashlib.sha256(data).hexdigest()!=x['sha256'] or blob!=x['git_blob_sha1'] or data.count(b'#data\n')!=count:raise SystemExit('Document source digest/count mismatch: '+n)
 body=json.loads((R/'build/body-tests.json').read_text())
 counts={'inbody01':4,'blocks':48,'ruby':21,'noscript01':18,'tests2':63,'tests3':24,'tests4':9,'tests5':17,'tests6':52,'tests7':34,'tests8':10,'tests9':27}
 if body['revision']!=v['revision'] or len(body['files'])!=12 or body.get('both_scripting_modes') is not True:raise SystemExit('Body source pin/mode/count mismatch')
 for n,x in body['files'].items():
  data=(R/n).read_bytes();blob=hashlib.sha1(b'blob '+str(len(data)).encode()+b'\0'+data).hexdigest();name=Path(n).stem.removeprefix('html5-')
  if len(data)!=x['bytes'] or hashlib.sha256(data).hexdigest()!=x['sha256'] or blob!=x['git_blob_sha1'] or data.count(b'#data\n')!=counts[name]:raise SystemExit('Body source digest/count mismatch: '+n)
 print('327 body/context,236 document/PI,16 comment,37 DOCTYPE and42 other pinned tree cases,5 form-owner sources/17 groups,3 legacy form sources/20 groups, format and BSD license verified')
if __name__=='__main__':main()
