package worker

import "time"

func Classify(err error) string {
	if err != nil {
		return "failed"
	} else {
		return "ok"
	}
	return "unknown"
}

func Poll(tick func() bool) {
	for {
		if tick() {
			time.Sleep(time.Second)
		}
	}
	tick()
}
