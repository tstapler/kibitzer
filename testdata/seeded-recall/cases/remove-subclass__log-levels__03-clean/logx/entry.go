package logx

type Entry struct {
	Msg   string
	Level int
}

func Warn(m string) Entry  { return Entry{m, 2} }
func Fatal(m string) Entry { return Entry{m, 4} }

func Loud(e Entry) bool { return e.Level >= 2 }
