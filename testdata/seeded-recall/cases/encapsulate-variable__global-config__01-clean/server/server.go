package server

import "m/config"

func Start() { config.SetDebug(true); config.SetTimeout(60) }
