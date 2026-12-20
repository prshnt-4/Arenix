#include <stdio.h>
#include <assert.h>
#include <string.h>
#include "region_alloc.h"

int main(void) {
    assert(ra_name() != NULL);
    assert(strcmp(ra_name(), "Arenix") == 0);
    assert(ra_api_version() == RA_API_VERSION);
    assert(ra_capabilities() == 0);

    printf("Allocator: %s\n", ra_name());
    printf("API Version: %u\n", ra_api_version());
    printf("Capabilities: %u\n", ra_capabilities());
    printf("FFI smoke test passed\n");

    return 0;
}