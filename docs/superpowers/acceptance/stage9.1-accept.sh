# Stage 9.1 acceptance, sourced into a running zsh or bash. Every status is ws's own.
_t=$(mktemp -d)
if [ -n "${ZSH_VERSION:-}" ]; then _body=$(functions ws); else _body=$(declare -f ws); fi
echo "function body: ws.py lines=$(printf '%s\n' "$_body" | grep -c 'ws\.py') pointer-path lines=$(printf '%s\n' "$_body" | grep -c '\.local/bin/ws"')"
ws status --json >"$_t/status.json"
_s=$?
echo "status exit=$_s"
ws reconcile --list >"$_t/reconcile.list"
_r=$?
echo "reconcile exit=$_r: $(head -1 "$_t/reconcile.list" | cut -c1-60)"
ws help >"$_t/help"
echo "help exit=$? ($(wc -l <"$_t/help") lines)"
ws complete re >"$_t/complete"
echo "complete exit=$?: $(tr '\n' ' ' <"$_t/complete")"
ws reconcile --no-such-flag >/dev/null 2>&1
echo "a usage error's exit=$? (expect 2)"
ws status --json 'an argument with spaces' >/dev/null 2>"$_t/arg.err"
echo "odd argument exit=$? ($(grep -c 'an argument with spaces' "$_t/arg.err") mention(s) of it, whole)"
cd /tmp && ws open --cd "$HOME/.config/mise" >/dev/null
echo "open exit=$? now in: ${PWD/#$HOME/~}"
cd "$HOME"
# wsa only when it is safe: both commands succeeded, the status is valid, every managed
# entry is applied, and there is nothing to reconcile. Anything else: not applied.
_all=$(python3 -c 'import json,sys
d=json.load(open(sys.argv[1])); f=d["files"]
assert isinstance(f,list) and len(f)>0 and all(isinstance(x,dict) and x.get("state")=="applied" for x in f)
print(len(f))' "$_t/status.json" 2>/dev/null) || _all=""
if [ "$_s" -eq 0 ] && [ "$_r" -eq 0 ] && [ -n "$_all" ] && grep -q '^Nothing to reconcile' "$_t/reconcile.list" && [ "$(wc -l <"$_t/reconcile.list")" -le 1 ]; then
  wsa >"$_t/wsa.out" 2>&1
  echo "wsa: all $_all entries applied and nothing to reconcile, so it was run: exit=$?"
else
  echo "wsa: NOT run (status exit=$_s, reconcile exit=$_r, all-applied count='${_all}', list: $(head -1 "$_t/reconcile.list" | cut -c1-50))"
fi
rm -rf "$_t"
unset _t _body _s _r _all
