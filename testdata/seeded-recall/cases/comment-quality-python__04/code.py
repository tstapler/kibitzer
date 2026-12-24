def slugify(title):
    # This function takes a title, which is a string, and turns it into a slug. To do this it
    # first converts the entire title to lower case characters by calling the lower method on it.
    # After that it splits the lowercase title into a list of words using the split method with no
    # arguments, which splits on any run of whitespace. Finally it joins all of those words back
    # together into one single string using a hyphen character as the separator between each word,
    # and the resulting string is what gets returned to whoever called the function.
    return "-".join(title.lower().split())
