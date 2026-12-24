import re

# North-American numbers are 10 digits; anything longer is assumed to carry a country code.
def normalize_phone(raw):
    digits = re.sub(r"\D", "", raw)
    if len(digits) == 10:
        return "+1" + digits
    return "+" + digits
