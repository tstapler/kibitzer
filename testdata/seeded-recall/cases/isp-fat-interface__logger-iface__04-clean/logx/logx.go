package logx

type Logger interface {
	Info(string)
	Error(string)
}

type Leveled interface {
	Logger
	Debug(string)
	Warn(string)
}

type Controller interface {
	SetLevel(int)
	Flush()
}

type Nop struct{}

func (Nop) Info(string)  {}
func (Nop) Error(string) {}
