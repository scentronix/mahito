#!/usr/bin/env bash
# usage: record_v1.sh OUTDIR [case...]
MA=${MA:-ma}; here=$(cd "$(dirname "$0")" && pwd); out=$1; shift
cases=("$@"); [ ${#cases[@]} = 0 ] && cases=($(ls $here/cases | sed 's/\.js$//'))
for c in "${cases[@]}"; do
  { cat $here/lib.js; cat $here/cases/$c.js; } > /tmp/mahito-case-$$.js
  $MA -s facts2 run /tmp/mahito-case-$$.js --probe --json > $out/$c.raw.json 2>/dev/null
  python3 - "$out" "$c" <<'PY'
import json,sys,os
out,c=sys.argv[1:]
r=json.load(open(f"{out}/{c}.raw.json")); os.remove(f"{out}/{c}.raw.json")
if not r.get("ok"): print("FAIL",c,json.dumps(r["error"])[:300]); sys.exit()
v=r["result"].get("result",r["result"]) if isinstance(r["result"],dict) else r["result"]
json.dump(v,open(f"{out}/{c}.json","w"),indent=1); print("ok  ",c,len(v),[ (b["faces"],b["edges"],b["vertices"],round(b["volume"],6)) for b in v][:2])
PY
done; rm -f /tmp/mahito-case-$$.js
