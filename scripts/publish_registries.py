"""Publish the tagged crate and its verified release assets from the maintainer's Mac."""
import configparser
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
from urllib.error import HTTPError
from urllib.request import Request, urlopen


REPO = "rvben/p2000-cli"


def output(*args, cwd=None):
    return subprocess.check_output(args, cwd=cwd, text=True).strip()


def release_files(tag, directory):
    version = tag[1:]
    release = json.loads(output("gh", "api", f"repos/{REPO}/releases/tags/{tag}"))
    if release["tag_name"] != tag or release["draft"]:
        raise ValueError(f"Expected a published GitHub release for {tag}")
    wheel = re.compile(rf"p2000-{re.escape(version)}-py3-none-(macosx_\d+_\d+_(?:arm64|x86_64)|manylinux_2_35_(?:aarch64|x86_64))\.whl")
    assets = {}
    platforms = set()
    for asset in release["assets"]:
        name = asset["name"]
        match = wheel.fullmatch(name)
        if match:
            platforms.add(re.sub(r"^macosx_\d+_\d+_", "macos_", match[1]))
        elif name != f"p2000-{version}.tar.gz":
            raise ValueError(f"Unexpected release asset: {name}")
        assets[name] = asset["digest"]
    expected = {"macos_arm64", "macos_x86_64", "manylinux_2_35_aarch64", "manylinux_2_35_x86_64"}
    if platforms != expected or len(assets) != 5 or f"p2000-{version}.tar.gz" not in assets:
        raise ValueError(f"Incomplete distribution set for {tag}: {sorted(assets)}")
    subprocess.run(["gh", "release", "download", tag, "-R", REPO, "--dir", directory], check=True)
    paths = []
    for name, digest in assets.items():
        path = directory / name
        if "sha256:" + hashlib.sha256(path.read_bytes()).hexdigest() != digest:
            raise ValueError(f"GitHub digest mismatch: {name}")
        paths.append(path)
    return paths


def publish_crate(source, version):
    request = Request(f"https://crates.io/api/v1/crates/p2000/{version}", headers={"User-Agent": "p2000-release"})
    try:
        with urlopen(request, timeout=20) as result:
            checksum = json.load(result)["version"]["checksum"]
    except HTTPError as e:
        if e.code != 404:
            raise
        subprocess.run(["cargo", "publish", "--locked", "--registry", "crates-io"], cwd=source, check=True)
        return
    target = source / "target"
    subprocess.run(["cargo", "package", "--locked", "--target-dir", target], cwd=source, check=True)
    crate = target / "package" / f"p2000-{version}.crate"
    if hashlib.sha256(crate.read_bytes()).hexdigest() != checksum:
        raise ValueError(f"crates.io already serves different bytes for {version}")


def main():
    metadata = json.loads(output("cargo", "metadata", "--no-deps", "--format-version", "1"))
    version = metadata["packages"][0]["version"]
    tag = "v" + version
    commit = output("git", "rev-parse", "HEAD")
    ref = f"refs/tags/{tag}"
    remote = dict(line.split()[::-1] for line in output("git", "ls-remote", "origin", ref, ref + "^{}").splitlines())
    if remote.get(ref + "^{}", remote.get(ref)) != commit or output("git", "rev-parse", tag + "^{commit}") != commit:
        raise ValueError(f"Local HEAD and the local and remote {tag} must identify the same commit")
    subprocess.run(["tarry", "gh", "run", "-R", REPO, "--workflow", "release.yml", "--branch", tag, "--timeout", "45m"], check=True)
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        source = root / "source"
        subprocess.run(["git", "clone", "--quiet", "--no-checkout", "--local", ".", source], check=True)
        subprocess.run(["git", "checkout", "--quiet", "--detach", commit], cwd=source, check=True)
        files = release_files(tag, root / "dist")
        env = os.environ.copy()
        token = env.get("UV_PUBLISH_TOKEN") or env.get("PYPI_API_TOKEN")
        if not token:
            config = configparser.RawConfigParser()
            config.read(Path.home() / ".pypirc")
            token = config.get("pypi", "password", fallback=None)
        if not token:
            raise ValueError("Set UV_PUBLISH_TOKEN or configure the pypi password in ~/.pypirc")
        env["UV_PUBLISH_TOKEN"] = token
        command = ["uv", "publish", "--publish-url", "https://upload.pypi.org/legacy/",
                   "--check-url", "https://pypi.org/simple/", "--trusted-publishing", "never"]
        subprocess.run([*command, "--dry-run", *files], env=env, check=True)
        publish_crate(source, version)
        subprocess.run([*command, *files], env=env, check=True)


if __name__ == "__main__":
    main()
