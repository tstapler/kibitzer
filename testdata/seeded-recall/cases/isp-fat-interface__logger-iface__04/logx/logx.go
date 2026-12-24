package logx

type Logger interface {
	Debug(string)
	Info(string)
	Warn(string)
	Error(string)
	Fatal(string)
	With(k, v string) Logger
	SetLevel(int)
	Flush()
}

type Nop struct{}

func (Nop) Debug(string)              {}
func (Nop) Info(string)               {}
func (Nop) Warn(string)               {}
func (Nop) Error(string)              {}
func (Nop) Fatal(string)              {}
func (n Nop) With(k, v string) Logger { return n }
func (Nop) SetLevel(int)              {}
func (Nop) Flush()                    {}
