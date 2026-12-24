package media

type Player interface {
	Play()
	Pause()
	Stop()
}

type Recorder interface {
	Record()
	StopRecord()
}

type Screen interface {
	Display(msg string)
	Brightness(n int)
}

type Networked interface {
	Connect(addr string) error
	Disconnect()
	Firmware() string
}

type Speaker struct{ playing bool }

func (s *Speaker) Play()  { s.playing = true }
func (s *Speaker) Pause() { s.playing = false }
func (s *Speaker) Stop()  { s.playing = false }

func Start(p Player) { p.Play() }
