def slugify(title):
    # Whitespace-only separators; punctuation is left for the URL layer to escape.
    return "-".join(title.lower().split())
