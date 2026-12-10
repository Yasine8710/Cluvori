# The gate: every commit must pass this. Run from anywhere: powershell -File scripts/check.ps1
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Push-Location (Join-Path $root 'src')
try {
  cargo fmt --all -- --check;                              if ($LASTEXITCODE) { throw 'fmt' }
  cargo clippy --workspace --all-targets -- -D warnings;   if ($LASTEXITCODE) { throw 'clippy' }
  cargo test --workspace;                                  if ($LASTEXITCODE) { throw 'test' }
  foreach ($t in Get-ChildItem (Join-Path $root 'tests\ui\test_*.py')) {
    python $t.FullName;                                    if ($LASTEXITCODE) { throw "ui $($t.Name)" }
  }
  Write-Host 'gate: ok'
} finally {
  Pop-Location
}
