package server

import "m/config"

func Start() { config.Current.Debug = true; config.Current.Timeout = 60 }
