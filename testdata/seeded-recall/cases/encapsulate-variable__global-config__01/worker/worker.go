package worker

import "m/config"

func Run() int {
	config.Current.Region = "eu-west"
	return config.Current.Timeout
}
