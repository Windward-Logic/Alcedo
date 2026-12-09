# Runs the engine tests on Windows and prints a short pass/fail summary.
# Usage (PowerShell, from the repo root): .\scripts\desktop-check.ps1
$ErrorActionPreference = 'Continue'
$packages = 'alcedo-core','alcedo-html','alcedo-store','alcedo-imap','alcedo-smtp',
            'alcedo-oauth','alcedo-sync','alcedo-pgp','alcedo-app','alcedo-i18n'
$cargoArgs = @('test')
foreach ($p in $packages) { $cargoArgs += '-p'; $cargoArgs += $p }

& cargo @cargoArgs
if ($LASTEXITCODE -eq 0) {
    Write-Host 'PASS: engine crates build and pass their tests on Windows.' -ForegroundColor Green
    exit 0
}
Write-Host "FAIL: cargo test exited with code $LASTEXITCODE." -ForegroundColor Red
exit $LASTEXITCODE
