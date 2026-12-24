package logx

var LogLevel = 1

func Enabled(l int) bool { return l >= LogLevel }
