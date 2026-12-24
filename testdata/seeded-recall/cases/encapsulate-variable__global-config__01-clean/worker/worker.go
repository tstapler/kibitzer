package worker

import "m/config"

func Run() int {
	config.SetRegion("eu-west")
	return config.Get().Timeout
}
