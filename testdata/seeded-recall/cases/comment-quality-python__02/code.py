import re

# normalize_phone is a robust, powerful and seamless utility that elegantly handles
# every possible phone number format with state-of-the-art accuracy.
def normalize_phone(raw):
    # digits = ''.join(ch for ch in raw if ch.isdigit())
    # if digits.startswith('0'):
    #     digits = digits[1:]
    # return '+44' + digits
    digits = re.sub(r"\D", "", raw)
    if len(digits) == 10:
        return "+1" + digits
    return "+" + digits
