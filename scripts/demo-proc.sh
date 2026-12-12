#!/usr/bin/env bash
# Process helpers shared by scripts/demo-up.sh and scripts/demo-down.sh (sourced, not run).
#
# A process is stopped only after its identity is checked. A saved process id alone proves nothing: after a reboot
# or a crash the id can belong to any other program. State file: line 1 = process id, line 2 = marker.
#   marker = path of the binary (api, worker), or  web:<port>:<repository root>  (the web dev server)

demo_windows() { command -v taskkill >/dev/null 2>&1; }

remember_proc() { printf '%s\n%s\n' "$2" "$3" >"$1"; } # $1 state file, $2 process id, $3 marker

demo_proc_ids() { # $1 state file → ids of the running processes that match its marker, one per line
  local pid="" marker="" port="" root="" args=""
  [ -f "$1" ] || return 0
  { read -r pid; read -r marker; } <"$1" || true
  [ -n "$marker" ] || return 0
  case "$marker" in web:*) port="${marker#web:}"; root="${port#*:}"; port="${port%%:*}" ;; esac
  if demo_windows; then
    # The shell's own id is not the program's id on Windows, so search by identity instead of by id.
    if [ -n "$port" ]; then
      # shellcheck disable=SC2016 # PowerShell variables
      DEMO_ROOT="$(cygpath -w "$root")" DEMO_PORT_ARG=" --port $port --strictPort" powershell.exe -NoProfile -Command '
        Get-CimInstance Win32_Process | Where-Object { $_.Name -eq "node.exe" -and $_.CommandLine } | Where-Object {
          $c = $_.CommandLine.ToLower()
          $c.Contains(($env:DEMO_ROOT + "\").ToLower()) -and $c.Contains("vite.js") -and
          $c.TrimEnd().EndsWith($env:DEMO_PORT_ARG.ToLower()) } | ForEach-Object { $_.ProcessId }'
    else
      # shellcheck disable=SC2016 # PowerShell variables
      DEMO_EXE="$(cygpath -w "$marker")" powershell.exe -NoProfile -Command '
        Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -eq $env:DEMO_EXE } |
          ForEach-Object { $_.ProcessId }'
    fi | tr -d '\r'
    return 0
  fi
  [[ "$pid" =~ ^[0-9]+$ ]] || return 0
  args="$(ps -o args= -p "$pid" 2>/dev/null || true)"
  if [ -n "$port" ]; then
    [[ "$args" == *"$root/web"* && "$args" == *"--port $port --strictPort"* ]] && echo "$pid"
  else
    [[ "$args" == "$marker" || "$args" == "$marker "* ]] && echo "$pid"
  fi
  return 0
}

stop_proc() { # $1 state file → stop the matching processes with their children, then forget the file
  local id
  for id in $(demo_proc_ids "$1"); do
    if demo_windows; then
      taskkill //PID "$id" //T //F >/dev/null 2>&1 || true
    else
      pkill -TERM -P "$id" 2>/dev/null || true
      kill "$id" 2>/dev/null || true
    fi
  done
  rm -f "$1"
}
