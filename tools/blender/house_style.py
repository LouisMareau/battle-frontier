"""The house style, read from house_style.md beside this file: the game's one look, which every
prompt of a model request carries (run_claude.py), whatever its style, pictures or notes say.

    import house_style
    house_style.text(record)    the common block, the textures block and the record's kind's
"""
from pathlib import Path

FILE = Path(__file__).resolve().parent / "house_style.md"
# the blocks every prompt gets, in this order, before its kind's
COMMON = ("common", "textures")
# the block of each kind the kit makes (model_requests.py's KINDS); a character's creature
# variety gets the creature's
KIND_BLOCKS = {"character": "character", "prop": "prop", "grass": "environment", "flower": "environment", "rock": "environment",
               "tree": "environment", "environment": "environment", "floor": "floor"}
# the games whose look the house style follows, for every kind
HOUSE_GAMES = "Wuthering Waves and Genshin Impact"


def blocks(path=FILE):
    """Each `## name` section of house_style.md, its text stripped, by name (the text before the
    first heading is about the file and is left out)."""
    out, name, lines = {}, None, []
    for line in Path(path).read_text(encoding="utf-8").splitlines():
        if line.startswith("## "):
            if name:
                out[name] = "\n".join(lines).strip()
            name, lines = line[3:].strip().lower(), []
        elif name:
            lines.append(line)
    if name:
        out[name] = "\n".join(lines).strip()
    return out


def block_of(record):
    """The name of a request's kind's block: a creature (the character kind's creature variety)
    gets the creature's, a kind of the user's own the one it's made as."""
    if record.get("variety") == "creature" or record.get("kind_id") == "creature":
        return "creature"
    return KIND_BLOCKS.get(record.get("kind"), "prop")


def text(record, path=FILE):
    """What every prompt of the request says of its look: the common block, the textures block
    and its kind's."""
    found = blocks(path)
    return "\n".join(found[name] for name in COMMON + (block_of(record),))
