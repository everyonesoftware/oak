const assert = require('node:assert/strict');
const { spawnSync } = require('node:child_process');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

const [code, vsix, staging = os.tmpdir()] = process.argv.slice(2);
assert.ok(code && vsix, 'Usage: node scripts/test-vscode.cjs <Code.exe> <Oak.vsix> [scratch directory]');
assert.ok(fs.statSync(code).isFile(), 'Expected a VS Code executable');
assert.ok(fs.existsSync(vsix), 'Build the Oak VSIX before running the installed-extension tests');

const work = fs.mkdtempSync(path.join(path.resolve(staging), 'oak-vscode-test-'));
const profile = path.join(work, 'profile');
const extensions = path.join(work, 'extensions');
const profileArgs = ['--user-data-dir', profile, '--extensions-dir', extensions];
const cliEnv = { ...process.env, ELECTRON_RUN_AS_NODE: '1' };
const hostEnv = { ...process.env };
delete hostEnv.ELECTRON_RUN_AS_NODE;

function cliPath() {
    const root = path.dirname(path.resolve(code));
    const entry = path.join('resources', 'app', 'out', 'cli.js');
    if (fs.existsSync(path.join(root, entry))) return path.join(root, entry);
    // Windows user installations can keep the active app in a version subdirectory.
    const launcher = fs.readFileSync(path.join(root, 'bin', 'code.cmd'), 'utf8');
    const versionFolder = /"%~dp0\.\.\\([a-z0-9]+)\\resources\\app\\out\\cli\.js"/i.exec(launcher)?.[1];
    assert.ok(versionFolder, 'Could not find the active VS Code CLI entrypoint');
    return path.join(root, versionFolder, entry);
}

function run(args, env) {
    const result = spawnSync(path.resolve(code), args, { encoding: 'utf8', env, timeout: 120_000 });
    process.stdout.write(result.stdout ?? '');
    process.stderr.write(result.stderr ?? '');
    if (result.error) throw result.error;
    assert.equal(result.status, 0, `VS Code exited with ${result.status ?? result.signal}`);
    return result.stdout;
}

try {
    const cli = cliPath();
    run([cli, ...profileArgs, '--install-extension', path.resolve(vsix)], cliEnv);
    const listed = run([cli, ...profileArgs, '--list-extensions', '--show-versions'], cliEnv);
    const found = [...listed.matchAll(/^everyonesoftware\.oak@(0\.1\.\d+)\r?$/gm)];
    assert.equal(found.length, 1, 'Expected exactly one installed Oak extension');
    const installed = run([cli, ...profileArgs, '--locate-extension', 'everyonesoftware.oak'], cliEnv).trim();
    assert.equal(path.dirname(installed).toLowerCase(), extensions.toLowerCase(), 'Expected the isolated installation');
    assert.ok(fs.statSync(path.join(installed, 'bin', 'oak.exe')).isFile(), 'The VSIX must contain its own compiler');
    const results = run([
        ...profileArgs, '--skip-welcome', '--skip-release-notes', '--disable-workspace-trust',
        '--telemetry-level', 'off',
        `--extensionDevelopmentPath=${installed}`,
        `--extensionTestsPath=${path.resolve(__dirname, '../extension/vscode/test/suite.cjs')}`,
    ], hostEnv);
    assert.match(results, /Oak extension host assertions passed/, 'Expected the Oak suite to run in the extension host');
} finally {
    fs.rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
}
