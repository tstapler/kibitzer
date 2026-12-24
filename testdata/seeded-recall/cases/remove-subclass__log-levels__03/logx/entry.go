package logx

type Entry struct{ Msg string }

func (Entry) Level() int { return 0 }
