# Stage 9.1 acceptance. Source it into a running zsh or bash:
#
#   source ~/.config/mise/docs/superpowers/acceptance/stage9.1-accept.sh
#
# Every status printed is ws's own. It leaves the shell as it found it: the working
# directory is put back whatever happens (one check changes it on purpose), nothing it uses
# stays defined, and no shell option is changed. `wsa` is run only when that is safe.
_ws_s91_accept() {
  local t body s r all
  t=$(mktemp -d) || return 1
  if [ -n "${ZSH_VERSION:-}" ]; then body=$(functions ws); else body=$(declare -f ws); fi
  echo "function body: ws.py lines=$(printf '%s\n' "$body" | grep -c 'ws\.py') pointer-path lines=$(printf '%s\n' "$body" | grep -c '\.local/bin/ws"')"
  ws status --json >"$t/status.json"
  s=$?
  echo "status exit=$s"
  ws reconcile --list >"$t/reconcile.list"
  r=$?
  echo "reconcile exit=$r: $(head -1 "$t/reconcile.list" | cut -c1-60)"
  ws help >"$t/help"
  echo "help exit=$? ($(wc -l <"$t/help") lines)"
  ws complete re >"$t/complete"
  echo "complete exit=$?: $(tr '\n' ' ' <"$t/complete")"
  ws reconcile --no-such-flag >/dev/null 2>&1
  echo "a usage error's exit=$? (expect 2)"
  ws status --json 'an argument with spaces' >/dev/null 2>"$t/arg.err"
  echo "odd argument exit=$? ($(grep -c 'an argument with spaces' "$t/arg.err") mention(s) of it, whole)"
  # The working-directory hand-back: from somewhere else, ws moves this shell.
  if cd /tmp; then
    ws open --cd "$HOME/.config/mise" >/dev/null
    echo "open exit=$? now in: $(pwd | sed "s#^$HOME#~#")"
  fi
  # wsa only when it is safe: both commands succeeded, the status is valid, every managed
  # entry is applied, and there is nothing to reconcile. Anything else: not applied.
  all=$(python3 -c 'import json,sys
d=json.load(open(sys.argv[1])); f=d["files"]
assert isinstance(f,list) and len(f)>0 and all(isinstance(x,dict) and x.get("state")=="applied" for x in f)
print(len(f))' "$t/status.json" 2>/dev/null) || all=""
  if [ "$s" -eq 0 ] && [ "$r" -eq 0 ] && [ -n "$all" ] && grep -q '^Nothing to reconcile' "$t/reconcile.list" && [ "$(wc -l <"$t/reconcile.list")" -le 1 ]; then
    wsa >"$t/wsa.out" 2>&1
    echo "wsa: all $all entries applied and nothing to reconcile, so it was run: exit=$?"
  else
    echo "wsa: NOT run (status exit=$s, reconcile exit=$r, all-applied count='${all}', list: $(head -1 "$t/reconcile.list" | cut -c1-50))"
  fi
  rm -rf "$t"
}
_ws_s91_start=$PWD
_ws_s91_accept
# Back where the caller was, however the checks went, and nothing left defined.
cd -- "$_ws_s91_start" || echo "could not return to $_ws_s91_start" >&2
unset -f _ws_s91_accept
unset _ws_s91_start
