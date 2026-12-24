import time


class TransientError(Exception):
    pass


def run_with_retry(operation, limit, delay):
    attempt = 0
    while True:
        try:
            return operation()
        except TransientError:
            attempt += 1
            if attempt >= limit:
                raise
            time.sleep(delay * attempt)
