from robot.api.deco import keyword
from pathlib import Path


@keyword("Objective Count Should Be Done")
def objective_count_should_be_done(observation, expected):
    done = [
        node
        for node in observation.elements
        if node.role.casefold() == "listitem"
        and "pg-objectives__item--done" in (node.class_name or "").casefold()
    ]
    if len(done) != int(expected):
        raise AssertionError(
            f"expected {expected} completed objective(s), found {len(done)}"
        )


@keyword("Get Popup Secret Code")
def get_popup_secret_code(observation):
    matches = [
        node.name
        for node in observation.elements
        if node.role.casefold() == "text"
        and node.name
        and len(node.name) == 6
        and node.name.isalnum()
        and node.name.upper() == node.name
    ]
    if len(matches) != 1:
        raise AssertionError(f"expected one six-character popup code, found {matches!r}")
    return matches[0]


@keyword("Feed Should Be Fully Loaded")
def feed_should_be_fully_loaded(observation):
    statuses = [
        node for node in observation.elements
        if (node.class_name or "").casefold() == "pg-status"
    ]
    if len(statuses) != 1:
        raise AssertionError(f"expected one feed status, found {len(statuses)}")
    texts = [
        node.name for node in observation.descendants(observation.element(statuses[0].element_index))
        if node.role.casefold() == "text" and node.name
    ]
    normalized = "".join(texts).replace(" ", "")
    if "100of100itemsloaded" not in normalized:
        raise AssertionError(f"feed is not fully loaded: {texts!r}")


@keyword("Create Upload Fixtures")
def create_upload_fixtures(output_dir):
    fixture_dir = Path(output_dir) / "upload-fixtures"
    fixture_dir.mkdir(parents=True, exist_ok=True)
    contents = {
        "single": ("single-upload.txt", "Lastest single upload fixture\n"),
        "multi_one": ("multi-one.txt", "one\n"),
        "multi_two": ("multi-two.txt", "two\n"),
        "multi_three": ("multi-three.txt", "three\n"),
        "drop_zone": ("drop-zone.txt", "drop zone fixture\n"),
    }
    paths = {}
    for key, (name, content) in contents.items():
        path = fixture_dir / name
        path.write_text(content, encoding="utf-8")
        paths[key] = str(path)
    oversized = fixture_dir / "oversized.bin"
    oversized.write_bytes(b"x" * (1024 * 1024 + 1))
    paths["oversized"] = str(oversized)
    return paths


@keyword("Build Multi File Dialog Value")
def build_multi_file_dialog_value(*paths):
    return " ".join(f'"{path}"' for path in paths)


@keyword("Select New File Dialog")
def select_new_file_dialog(before, after, expected_app):
    old_ids = {str(window.id) for window in before}
    matches = [
        window
        for window in after
        if str(window.id) not in old_ids
        and window.app.casefold() == str(expected_app).casefold()
    ]
    if len(matches) != 1:
        summary = [(window.id, window.app, window.title) for window in matches]
        raise AssertionError(f"expected one new file dialog, found {summary!r}")
    return matches[0]


@keyword("Find File Name Box")
def find_file_name_box(observation):
    matches = [
        node
        for node in observation.elements
        if node.role.casefold() == "textbox"
        and "visible" in node.states
        and (
            str(node.automation_id or "") == "1148"
            or "file name" in (node.name or "").casefold()
            or "文件名" in (node.name or "")
        )
    ]
    if len(matches) != 1:
        raise AssertionError(f"expected one file-name box, found {len(matches)}")
    return observation.element(matches[0].element_index)


@keyword("Get Unique Ancestor By Class")
def get_unique_ancestor_by_class(observation, element, role, class_name):
    matches = [
        node
        for node in observation.ancestors(element)
        if node.role.casefold() == role.casefold()
        and (node.class_name or "").casefold() == class_name.casefold()
    ]
    if len(matches) != 1:
        raise AssertionError(
            f"expected one {role!r} ancestor with class {class_name!r}, "
            f"found {len(matches)}"
        )
    return observation.element(matches[0].element_index)


@keyword("Named Element Count Should Be")
def named_element_count_should_be(observation, role, name, expected):
    matches = [
        node
        for node in observation.elements
        if node.role.casefold() == role.casefold()
        and (node.name or "").casefold() == name.casefold()
    ]
    if len(matches) != int(expected):
        raise AssertionError(
            f"expected {expected} {role!r} element(s) named {name!r}, found {len(matches)}"
        )


@keyword("Find Following Sibling")
def find_following_sibling(observation, anchor, role, name):
    anchor_summary = next(
        node
        for node in observation.elements
        if node.element_index == anchor.element_index
    )
    parent_index = anchor_summary.parent_index
    matches = [
        node
        for node in observation.elements
        if node.parent_index == parent_index
        and node.element_index > anchor_summary.element_index
        and node.role.casefold() == role.casefold()
        and (node.name or "").casefold() == name.casefold()
    ]
    if not matches:
        raise AssertionError(
            f"no following sibling {role!r} named {name!r} was found"
        )
    return observation.element(min(matches, key=lambda node: node.element_index).element_index)


@keyword("Find Descendant By Name")
def find_descendant_by_name(observation, ancestor, role, name):
    by_index = {node.element_index: node for node in observation.elements}
    wanted_role = str(role).casefold()
    wanted_name = str(name).casefold()
    matches = []
    for node in observation.elements:
        if node.role.casefold() != wanted_role or (node.name or "").casefold() != wanted_name:
            continue
        parent_index = node.parent_index
        while parent_index is not None:
            if parent_index == ancestor.element_index:
                matches.append(node)
                break
            parent = by_index.get(parent_index)
            parent_index = None if parent is None else parent.parent_index
    if len(matches) != 1:
        raise AssertionError(
            f"expected one descendant {role!r} named {name!r}, found {len(matches)}"
        )
    return observation.element(matches[0].element_index)


@keyword("Named Element Should Be Enabled")
def named_element_should_be_enabled(observation, role, name):
    matches = [
        node for node in observation.elements
        if node.role.casefold() == str(role).casefold()
        and (node.name or "").casefold() == str(name).casefold()
        and "enabled" in node.states
    ]
    if len(matches) != 1:
        raise AssertionError(f"{role!r} named {name!r} is not uniquely enabled")


@keyword("Find Stop If Progress At Least")
def find_stop_if_progress_at_least(observation, minimum):
    bars = [node for node in observation.elements if node.role.casefold() == "progressbar"]
    if len(bars) != 1:
        raise AssertionError(f"expected one progressbar, found {len(bars)}")
    parent_index = bars[0].parent_index
    siblings = [node for node in observation.elements if node.parent_index == parent_index]
    values = [
        int(node.name)
        for node in siblings
        if node.role.casefold() == "text" and (node.name or "").isdigit()
    ]
    if not values or max(values) < int(minimum):
        return None
    stops = [
        node for node in siblings
        if node.role.casefold() == "button" and (node.name or "").casefold() == "stop"
    ]
    if len(stops) != 1:
        raise AssertionError(f"expected one Stop sibling, found {len(stops)}")
    return observation.element(stops[0].element_index)
