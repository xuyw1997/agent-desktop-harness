from robot.api.deco import keyword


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
