"""Pin the two author-side models. Only the explicit download command connects."""
from hashlib import sha256
from pathlib import Path

# MIT. See the model cards and original credits in the setup guide.
WEIGHTS = {
    "face.onnx": (
        "deepghs/anime_face_detection",
        "784dc4c0bb692351ddcdbe6131a050b17d3025d5",
        "face_detect_v1.4_n/model.onnx",
        "fd860b650a4377046842c3cd80d01b0b408bdfbdb4acee5759630f82c6ef04a9",
    ),
    "hrnet.safetensors": (
        "hysts/anime-face-detector-hrnetv2",
        "9b3435248b26aeb82e2a8578fe9d86d5d57158af",
        "model.safetensors",
        "e71271376406a743c01528a0460637fcc06e72aeeea583f85007cc72dc8b7a4a",
    ),
}


def verify(directory):
    for name, (_, _, _, digest) in WEIGHTS.items():
        path = directory / name
        if not path.is_file() or sha256(path.read_bytes()).hexdigest() != digest:
            raise ValueError(f"Missing or mismatched {name}. See the model setup guide.")


if __name__ == "__main__":
    import sys
    from urllib.request import urlopen

    if len(sys.argv) != 2:
        raise SystemExit("Usage: python weights.py <model-directory>")
    dest = Path(sys.argv[1])
    dest.mkdir(parents=True, exist_ok=True)
    for name, (project, revision, file, digest) in WEIGHTS.items():
        target = dest / name
        if not target.exists():
            with urlopen(f"https://huggingface.co/{project}/resolve/{revision}/{file}", timeout=90) as r:
                data = r.read(50_000_000)
            if sha256(data).hexdigest() != digest:
                raise ValueError(f"Unexpected contents for {name}")
            with target.open("xb") as out:
                out.write(data)
    verify(dest)
