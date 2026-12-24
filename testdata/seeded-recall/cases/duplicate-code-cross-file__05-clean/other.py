from shared import call_with_retry


def push_metrics(client):
    return call_with_retry(client.push, limit=3, delay=1)
