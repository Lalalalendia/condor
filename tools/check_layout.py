from pathlib import Path
import sys

errors = []
for path in Path("crates").rglob("*.rs"):
    count = len(path.read_text(encoding="utf-8").splitlines())
    test = "tests" in path.parts
    target, limit = (800, 1000) if test else (400, 600)
    if count > limit:
        errors.append(f"{path}: {count} > {limit}")
    elif count > target:
        print(f"warning: {path}: {count} > {target}")
if errors:
    print("\n".join(errors))
    sys.exit(1)
print("File size limits passed")
