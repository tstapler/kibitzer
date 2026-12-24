package app

import "m/logx"

func Quiet()   { logx.LogLevel = 3 }
func Verbose() { logx.LogLevel = 0 }
