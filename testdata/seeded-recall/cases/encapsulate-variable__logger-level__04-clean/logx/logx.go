package logx

var level = 1

func SetLevel(l int)     { level = l }
func Enabled(l int) bool { return l >= level }
