# SPDX-License-Identifier: Apache-2.0
"""Check DCO sign-offs for pull requests or an exact local staging range."""
import argparse
import json
import re
import subprocess

IDENTITY = re.compile(r"([^<>\r\n]+) <([^<>\s]+@[^<>\s]+)>")


def identity(value):
    match = IDENTITY.fullmatch(value.strip())
    if not match:
        raise ValueError("Invalid contributor identity")
    return match[1].strip().casefold(), match[2].casefold()


def validate(commit):
    details = commit["commit"]
    author = details["author"]
    expected = {identity(f'{author["name"]} <{author["email"]}>')}
    message = details["message"].replace("\r\n", "\n").rstrip()
    # The project accepts no co-author trailers, including agent attributions, anywhere in the message.
    if any(line.strip().casefold().startswith("co-authored-by:") for line in message.splitlines()):
        raise ValueError("Co-authored-by trailers are not accepted; commit with the author's own sign-off only")
    # Trailers must occupy the final paragraph, not quoted text in the body.
    trailers = message.rsplit("\n\n", 1)[-1].splitlines()
    signed = set()
    for line in trailers:
        if line.casefold().startswith("signed-off-by:"):
            signed.add(identity(line.split(":", 1)[1]))
    if not expected.issubset(signed):
        raise ValueError("Missing matching author Signed-off-by trailer; the contributor must supply their own sign-off")


def git(*arguments, input=None):
    return subprocess.run(
        ["git", "--no-replace-objects", *arguments], check=True, capture_output=True,
        input=input, encoding="utf-8", errors="strict",
    ).stdout


def validate_local(commit, human):
    validate(commit)
    details = commit["commit"]
    author = details["author"]
    if identity(f'{author["name"]} <{author["email"]}>') != human:
        raise ValueError("Staging commit author must match the authorized human")
    trailers = git("interpret-trailers", "--parse", input=details["message"]).splitlines()
    if len(trailers) != 1:
        raise ValueError("Staging accepts exactly one human Signed-off-by trailer")
    key, separator, value = trailers[0].partition(":")
    if not separator or key.casefold() != "signed-off-by" or identity(value) != human:
        raise ValueError("Staging requires the authorized human DCO sign-off")


def check_local(base, head, human):
    for commit in (base, head):
        if not re.fullmatch(r"[0-9a-f]{40}", commit) or git("cat-file", "-t", commit).strip() != "commit":
            raise ValueError("Staging DCO requires full commit SHAs")
    git("merge-base", "--is-ancestor", base, head)
    revision_range = f"{base}..{head}"
    if git("rev-list", "--min-parents=2", revision_range).strip():
        raise ValueError("Staging cannot introduce a merge commit")
    commits = git("rev-list", "--reverse", revision_range).splitlines()
    if not commits:
        raise ValueError("No new staging commits to check")
    for commit in commits:
        name, email, message = git("show", "-s", "--format=%an%x00%ae%x00%B", commit, "--").split("\0", 2)
        try:
            validate_local({"commit": {"author": {"name": name, "email": email}, "message": message}}, human)
        except ValueError as error:
            raise ValueError(f"{commit}: {error}") from error
    print(f"DCO checked {len(commits)} staging commits from {base} through {head}.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo")
    parser.add_argument("--pr", type=int)
    parser.add_argument("--local-base")
    parser.add_argument("--local-head")
    parser.add_argument("--human-name")
    parser.add_argument("--human-email")
    args = parser.parse_args()
    local = (args.local_base, args.local_head, args.human_name, args.human_email)
    if any(value is not None for value in local):
        if not all(local) or args.repo is not None or args.pr is not None:
            parser.error("Local staging needs --local-base, --local-head, --human-name and --human-email")
        try:
            check_local(args.local_base, args.local_head, identity(f"{args.human_name} <{args.human_email}>"))
        except (ValueError, subprocess.CalledProcessError) as error:
            raise SystemExit(f"Staging DCO refused: {error}") from error
        return
    if not args.repo or not args.pr or not re.fullmatch(r"[\w.-]+/[\w.-]+", args.repo) or args.pr <= 0:
        raise SystemExit("Invalid repository or PR number")
    # Use the API's declared count to reject its 250-commit response limit.
    pull = json.loads(subprocess.check_output(["gh", "api", f"repos/{args.repo}/pulls/{args.pr}"]))
    pages = json.loads(subprocess.check_output([
        "gh", "api", "--paginate", "--slurp", f"repos/{args.repo}/pulls/{args.pr}/commits?per_page=100"]))
    commits = [commit for page in pages for commit in page]
    if len(commits) != pull["commits"] or not commits:
        raise SystemExit("Cannot validate the complete PR commit inventory; split an oversized PR")
    failures = []
    for commit in commits:
        try:
            validate(commit)
        except (ValueError, KeyError) as error:
            failures.append(f'{commit["sha"][:12]}: {error}')
    if failures:
        raise SystemExit("\n".join(failures))
    print(f"DCO checked for all {len(commits)} PR commits.")


if __name__ == "__main__":
    main()
