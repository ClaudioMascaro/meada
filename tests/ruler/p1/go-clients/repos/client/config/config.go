// Package config holds the configuration of the clients. Each field names its variable in a tag.
package config

type (
	Config struct {
		App
		Api
		Portal
	}

	App struct {
		Skip bool `env:"APP_SKIP"`
	}

	Api struct {
		ApiHost string `env-required:"true" env:"FAITHFUL_HOST"`
	}

	Portal struct {
		PortalHost string `env-required:"true" env:"EMBEDONLY_HOST"`
	}
)

type Flat struct {
	Ctx struct {
		Host string `env-required:"true" env:"CTXONLY_HOST"`
	}
	Two struct {
		Host string `env-required:"true" env:"TWOWRAP_HOST"`
	}
	Trim struct {
		Host string `env-required:"true" env:"TRIMONLY_HOST"`
	}
}
