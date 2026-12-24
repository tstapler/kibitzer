package game

type Session struct {
	keys, buttons                   map[string]bool
	mouseX, mouseY                  int
	x, y, vx, vy, gravity, friction float64
	onGround                        bool
	score, combo, lives, highScore  int
	multiplier                      float64
	volume, musicVol                float64
	muted                           bool
	sounds                          []string
	peers                           []string
	latency, seq                    int
}

func (s *Session) KeyDown(k string)   { s.keys[k] = true }
func (s *Session) KeyUp(k string)     { s.keys[k] = false }
func (s *Session) Click(b string)     { s.buttons[b] = true }
func (s *Session) MoveMouse(x, y int) { s.mouseX, s.mouseY = x, y }
func (s *Session) Step(dt float64)    { s.vy -= s.gravity * dt; s.x += s.vx * dt; s.y += s.vy * dt }
func (s *Session) Land()              { s.onGround = true; s.vy = 0 }
func (s *Session) Jump() {
	if s.onGround {
		s.vy = 5
		s.onGround = false
	}
}
func (s *Session) Slide()     { s.vx *= 1 - s.friction }
func (s *Session) Hit(n int)  { s.combo++; s.score += n * s.combo * int(s.multiplier) }
func (s *Session) Miss()      { s.combo = 0; s.lives-- }
func (s *Session) Dead() bool { return s.lives <= 0 }
func (s *Session) Finish() {
	if s.score > s.highScore {
		s.highScore = s.score
	}
}
func (s *Session) Boost(m float64)     { s.multiplier = m }
func (s *Session) SetVolume(v float64) { s.volume = v }
func (s *Session) SetMusic(v float64)  { s.musicVol = v }
func (s *Session) Mute()               { s.muted = true }
func (s *Session) Play(n string) {
	if !s.muted {
		s.sounds = append(s.sounds, n)
	}
}
func (s *Session) Join(p string) { s.peers = append(s.peers, p) }
func (s *Session) Leave(p string) {
	for i, q := range s.peers {
		if q == p {
			s.peers = append(s.peers[:i], s.peers[i+1:]...)
			return
		}
	}
}
func (s *Session) Ping(ms int)   { s.latency = ms }
func (s *Session) NextSeq() int  { s.seq++; return s.seq }
func (s *Session) Lagging() bool { return s.latency > 150 }
