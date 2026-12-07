import os
import pathlib
import shutil
import subprocess
import tempfile
import unittest

HERE = pathlib.Path(__file__).resolve().parent
HOST_TOOLS = ('awk', 'bash', 'cat', 'chmod', 'dirname', 'find', 'mkdir', 'mktemp', 'openssl', 'realpath', 'rm', 'sleep')
CONTAINER_ENGINE = '''#!{bash}
set -u
case "$1" in
  pull|network|rm|logs) exit 0 ;;
  run) shift ;;
  *) exit 64 ;;
esac
declare -A mounts=()
work_dir=""
while [ $# -gt 0 ]; do
  case "$1" in
    -e)
      if [[ "$2" == CHECK=* ]]; then
        bash -n -c "${{2#CHECK=}}" || exit 2
        echo CHECK >> "$SCRIPTS_SEEN"
      fi
      shift 2 ;;
    -v)
      spec=$2
      host=${{spec%%:*}}
      rest=${{spec#*:}}
      guest=${{rest%%:*}}
      mounts[$guest]=$host
      if [ "$guest" = /work ]; then work_dir=$host; fi
      shift 2 ;;
    --name|--network|--network-alias) shift 2 ;;
    -d|--rm) shift ;;
    bash)
      if [ "$2" = -c ]; then
        bash -n -c "$3" || exit 2
        echo bash -c >> "$SCRIPTS_SEEN"
        if [ -n "$work_dir" ] && [[ "$3" == *test-repo-build.sh* ]]; then
          mkdir -p "$work_dir/served/good/v1.0.0" "$work_dir/served/older" "$work_dir/served/keys"
          printf '1.0.0\n' > "$work_dir/served/good/latest"
          : > "$work_dir/served/good/v1.0.0/Ardia-1.0.0-linux-x64.rpm"
          : > "$work_dir/served/older/Ardia-0.9.9-linux-x64.rpm"
          : > "$work_dir/served/ardia.asc"
          : > "$work_dir/served/keys/foreign.asc"
          if [ -n "${{mounts[/scripts]:-}}" ]; then
            bash -n "${{mounts[/scripts]}}/rpm/test-repo-build.sh" || exit 2
            echo test-repo-build.sh >> "$SCRIPTS_SEEN"
          fi
        fi
        exit 0
      fi
      host_script=${{mounts[$2]:-}}
      [ -n "$host_script" ] || exit 64
      bash -n "$host_script" || exit 2
      echo "bash $2" >> "$SCRIPTS_SEEN"
      exit 0 ;;
    python3)
      echo python3 >> "$SCRIPTS_SEEN"
      exit 0 ;;
    *) shift ;;
  esac
done
exit 64
'''
SCRIPTS = {
    'deb-install-test.sh': ('ardia.deb', ['bash -c'] * 2),
    'rpm-install-test.sh': ('ardia.rpm', ['bash -c'] * 2 + ['test-repo-build.sh'] + ['python3', 'bash /install-check.sh'] * 3),
    'flatpak-install-test.sh': ('ardia.flatpak', ['CHECK', 'bash -c'] * 2),
}


def run_with_stub_engine(script, package, root):
    tools = root / 'bin'
    tools.mkdir()
    for name in HOST_TOOLS:
        (tools / name).symlink_to(shutil.which(name))
    engine = tools / 'docker'
    engine.write_text(CONTAINER_ENGINE.format(bash=shutil.which('bash')))
    engine.chmod(0o755)
    (root / package).write_bytes(b'stand-in')
    seen = root / 'seen'
    seen.write_text('')
    result = subprocess.run(
        ['/usr/bin/env', 'bash', str(script), str(root / package)],
        cwd=root,
        env={'PATH': str(tools), 'HOME': str(root), 'SCRIPTS_SEEN': str(seen)},
        capture_output=True,
        text=True,
        timeout=60,
    )
    return result, seen.read_text().split('\n')[:-1]


MISSING_TOOLS = [name for name in HOST_TOOLS if shutil.which(name) is None]
TOOLS_REQUIRED = os.environ.get('ARDIA_REQUIRE_HOST_TOOLS') == '1'


@unittest.skipIf(MISSING_TOOLS and not TOOLS_REQUIRED, f'no {", ".join(MISSING_TOOLS)} on this host')
class InstallTestScriptTests(unittest.TestCase):
    def setUp(self):
        self.assertEqual(MISSING_TOOLS, [], 'ARDIA_REQUIRE_HOST_TOOLS=1 but the host lacks these tools')

    def test_every_script_the_install_tests_run_in_a_container_parses(self):
        for name, (package, expected) in SCRIPTS.items():
            with self.subTest(name), tempfile.TemporaryDirectory() as scratch:
                result, seen = run_with_stub_engine(HERE / name, package, pathlib.Path(scratch))
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
                self.assertEqual(sorted(seen), sorted(expected), result.stdout + result.stderr)

    def test_the_stub_engine_rejects_a_stray_brace_in_a_container_script(self):
        for name, (package, _) in SCRIPTS.items():
            with self.subTest(name), tempfile.TemporaryDirectory() as scratch:
                root = pathlib.Path(scratch)
                broken = root / name
                shutil.copy2(HERE / 'widevine-check.html', root / 'widevine-check.html')
                text = (HERE / name).read_text()
                if "\ncheck='\n" in text:
                    broken.write_text(text.replace("\ncheck='\n", "\ncheck='\n}\n", 1))
                else:
                    shutil.copytree(HERE / 'rpm', root / 'rpm')
                    broken.write_text(text)
                    check_file = root / 'rpm/install-check.sh'
                    check_file.write_text(check_file.read_text().replace('set -euo pipefail\n', 'set -euo pipefail\n}\n', 1))
                result, _ = run_with_stub_engine(broken, package, root)
                self.assertNotEqual(result.returncode, 0, result.stdout + result.stderr)
                self.assertIn("syntax error near unexpected token `}'", result.stdout + result.stderr)


if __name__ == '__main__':
    unittest.main()
