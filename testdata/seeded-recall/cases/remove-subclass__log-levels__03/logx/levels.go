package logx

type Warn struct{ Entry }

func (Warn) Level() int { return 2 }

type Fatal struct{ Entry }

func (Fatal) Level() int { return 4 }

func Loud(e interface{ Level() int }) bool { return e.Level() >= 2 }
