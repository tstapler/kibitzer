package game

type Audio struct {
	volume, musicVol float64
	muted            bool
	sounds           []string
}

func (a *Audio) SetVolume(v float64) { a.volume = v }
func (a *Audio) SetMusic(v float64)  { a.musicVol = v }
func (a *Audio) Mute()               { a.muted = true }
func (a *Audio) Play(n string) {
	if !a.muted {
		a.sounds = append(a.sounds, n)
	}
}
