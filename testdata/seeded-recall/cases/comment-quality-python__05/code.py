import time


def poll(client, job_id, interval):
    while True:
        status = client.status(job_id)
        # print('status', status)
        if status in ("done", "failed"):
            return status
        time.sleep(interval)
