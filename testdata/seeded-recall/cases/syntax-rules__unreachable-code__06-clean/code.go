package worker

import "time"

func Classify(err error) string {
	if err != nil {
		return "failed"
	}
	return "ok"
}

func Poll(tick func() bool) {
	for {
		if tick() {
			time.Sleep(time.Second)
		}
	}
}
