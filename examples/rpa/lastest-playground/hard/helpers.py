from robot.api.deco import keyword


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


@keyword("Get Nested Frame Token")
def get_nested_frame_token(observation):
    matches = [
        node.name
        for node in observation.elements
        if node.role.casefold() == "text"
        and (node.name or "").startswith("TOKEN-L2-")
    ]
    unique = list(dict.fromkeys(matches))
    if len(unique) != 1:
        raise AssertionError(f"expected one nested token, found {unique!r}")
    return unique[0]


@keyword("Find Normalized Named Element")
def find_normalized_named_element(observation, role, normalized_name):
    wanted = " ".join(str(normalized_name).split()).casefold()
    matches = [
        node
        for node in observation.elements
        if node.role.casefold() == str(role).casefold()
        and " ".join((node.name or "").split()).casefold() == wanted
    ]
    if len(matches) != 1:
        raise AssertionError(
            f"expected one normalized {role!r} named {normalized_name!r}, found {len(matches)}"
        )
    return observation.element(matches[0].element_index)


@keyword("Find Nth Named Element")
def find_nth_named_element(observation, role, name, ordinal):
    matches = [
        node
        for node in observation.elements
        if node.role.casefold() == str(role).casefold()
        and (node.name or "").casefold() == str(name).casefold()
    ]
    matches.sort(key=lambda node: node.element_index)
    index = int(ordinal) - 1
    if index < 0 or index >= len(matches):
        raise AssertionError(
            f"cannot select ordinal {ordinal} from {len(matches)} {role!r} elements named {name!r}"
        )
    return observation.element(matches[index].element_index)


@keyword("Shadow Counter Should Be At Least")
def shadow_counter_should_be_at_least(observation, minimum):
    prefix = "Shadow counter is at "
    values = [
        int(node.name[len(prefix):])
        for node in observation.elements
        if node.role.casefold() == "text"
        and (node.name or "").startswith(prefix)
        and node.name[len(prefix):].isdigit()
    ]
    if len(values) != 1 or values[0] < int(minimum):
        raise AssertionError(
            f"expected one shadow counter at least {minimum}, found {values!r}"
        )
