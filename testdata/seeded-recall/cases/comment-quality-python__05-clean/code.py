import time


def poll(client, job_id, interval):
    while True:
        status = client.status(job_id)
        # sleep after the check so a finished job returns immediately
        if status in ("done", "failed"):
            return status
        time.sleep(interval)
