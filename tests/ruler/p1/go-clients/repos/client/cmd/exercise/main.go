// Command exercise calls every client method once, so each request reaches the server of its base.
package main

import (
	"context"
	"errors"
	"log"
	"net"
	"net/http"
	"os"
	"reflect"
	"strconv"
	"strings"

	"example.com/client/config"
	"example.com/client/pkg/ctorarg"
	"example.com/client/pkg/ctorargdeps"
	"example.com/client/pkg/ctorargtrim"
	"example.com/client/pkg/ctordeps"
	"example.com/client/pkg/ctxonly"
	"example.com/client/pkg/embedonly"
	"example.com/client/pkg/faithful"
	"example.com/client/pkg/literal1"
	"example.com/client/pkg/literal1b"
	"example.com/client/pkg/literal1c"
	"example.com/client/pkg/literal1d"
	"example.com/client/pkg/literal2"
	"example.com/client/pkg/trimonly"
	"example.com/client/pkg/twowrap"
	"example.com/client/pkg/unread"
)

// A literal host has no variable of its own, so a connection to it is sent to the address in one.
var hosts = map[string]string{
	"literal1.example.test:80":  "LITERAL1_API_URL",
	"literal1b.example.test:80": "LITERAL1B_API_URL",
	"literal1d.example.test:80": "LITERAL1D_API_URL",
	"literal2.example.test:80":  "LITERAL2_API_URL",
	"fragments.example.test:80": "UNREAD_FRAGMENTS_URL",
}

func redirect() {
	transport := http.DefaultTransport.(*http.Transport)
	transport.Proxy = nil
	dialer := &net.Dialer{}
	transport.DialContext = func(ctx context.Context, network, address string) (net.Conn, error) {
		if name, ok := hosts[address]; ok {
			address = strings.TrimPrefix(os.Getenv(name), "http://")
		}
		return dialer.DialContext(ctx, network, address)
	}
}

// fill sets each string field from the variable its `env` tag names.
func fill(target reflect.Value) {
	for i := range target.NumField() {
		field := target.Field(i)
		switch field.Kind() {
		case reflect.Struct:
			fill(field)
		case reflect.String:
			field.SetString(os.Getenv(target.Type().Field(i).Tag.Get("env")))
		}
	}
}

func main() {
	redirect()
	ctx := context.Background()
	cfg := &config.Config{}
	flat := &config.Flat{}
	fill(reflect.ValueOf(cfg).Elem())
	fill(reflect.ValueOf(flat).Elem())
	first, second := strconv.Itoa(1), strconv.Itoa(2)
	applications := faithful.NewClient(cfg)

	err := errors.Join(
		ctxonly.NewClient(flat).ListOrders(ctx),
		twowrap.NewClient(flat).ListOrders(),
		trimonly.NewClient(flat).ListOrders(),
		embedonly.NewClient(cfg).ListOrders(),
		applications.GetApplication(ctx, first),
		applications.ListApplications(ctx),
		ctorarg.Run(ctx),
		ctorargtrim.Run(ctx),
		ctordeps.Run(ctx),
		ctorargdeps.Run(ctx),
		literal1.NewClient().GetRepo(ctx, first, second),
		literal1b.NewClient().Ping(ctx),
		literal1c.NewClient().GetRepo(ctx, first, second),
		literal1d.Run(ctx),
		literal2.NewClient("").GetRepo(ctx, first, second),
		unread.Returned(),
		unread.Parameter["orders"](os.Getenv("UNREAD_PARAMETER_URL")),
		unread.Fragments(ctx),
		unread.NoPath(),
	)
	if err != nil {
		log.Fatal(err)
	}
}
