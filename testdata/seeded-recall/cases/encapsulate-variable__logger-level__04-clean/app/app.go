package app

import "m/logx"

func Quiet()   { logx.SetLevel(3) }
func Verbose() { logx.SetLevel(0) }
