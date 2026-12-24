package media

type Device interface {
	Play()
	Pause()
	Stop()
	Record()
	StopRecord()
	Display(msg string)
	Brightness(n int)
	Connect(addr string) error
	Disconnect()
	Firmware() string
}

type Speaker struct{ playing bool }

func (s *Speaker) Play()                { s.playing = true }
func (s *Speaker) Pause()               { s.playing = false }
func (s *Speaker) Stop()                { s.playing = false }
func (s *Speaker) Record()              {}
func (s *Speaker) StopRecord()          {}
func (s *Speaker) Display(string)       {}
func (s *Speaker) Brightness(int)       {}
func (s *Speaker) Connect(string) error { return nil }
func (s *Speaker) Disconnect()          {}
func (s *Speaker) Firmware() string     { return "1.0" }

func Start(d Device) { d.Play() }
