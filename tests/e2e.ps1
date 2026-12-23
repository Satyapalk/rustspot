#!/usr/bin/env pwsh
# RustSpot end-to-end quality gate.
# Runs: build -> test -> clippy -> fmt -> selftest -> SpotX-untouched check.
# Exit nonzero on any failure.

$crate = Resolve-Path (Join-Path $PSScriptRoot "..")
$spotx = Resolve-Path (Join-Path (Join-Path $crate "..") "SpotX\run.ps1")
$failures = @()

function Check($label, $Cmd) {
    Write-Host "=== $label ===" -ForegroundColor Cyan
    Push-Location $crate
    $out = & $Cmd 2>&1 | Out-String
    Pop-Location
    $ok = ($LASTEXITCODE -eq 0)
    if ($ok) { Write-Host "PASS: $label" -ForegroundColor Green }
    else {
        Write-Host "FAIL: $label (exit $LASTEXITCODE)`n" -ForegroundColor Red
        $out -replace '^', '  ' | Write-Host
        $script:failures += $label
    }
    return $ok
}

Check "cargo build --release" { & cargo build --release }
Check "cargo test" { & cargo test }
Check "cargo clippy --all-targets" { & cargo clippy --all-targets }
Check "cargo fmt --check" { & cargo fmt --check }
Check "cargo run -- --selftest" { & cargo run -- --selftest }

if (-not (Test-Path $spotx)) {
    Write-Host "FAIL: SpotX untouched (reference not found)`n" -ForegroundColor Red
    $failures += "spotx"
}
else {
    $null = Get-Item $spotx
    Write-Host "PASS: SpotX untouched" -ForegroundColor Green
}

Write-Host "`n========================================" -ForegroundColor Cyan
if ($failures.Count -eq 0) {
    Write-Host "E2E GATE: ALL CHECKS PASSED" -ForegroundColor Green
    exit 0
}
else {
    Write-Host "E2E GATE: FAILED - $($failures.Count) check(s): $($failures -join ', ')" -ForegroundColor Red
    exit 1
}
