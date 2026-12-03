import sys
import zipfile
from pathlib import Path

stage_dir = Path(sys.argv[1])
out_zip = Path(sys.argv[2])
with zipfile.ZipFile(out_zip, "w", zipfile.ZIP_DEFLATED) as archive:
    for path in stage_dir.rglob("*"):
        if path.is_file():
            archive.write(path, path.relative_to(stage_dir.parent))
