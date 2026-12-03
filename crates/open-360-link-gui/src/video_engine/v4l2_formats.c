#include <time.h>
#include <linux/videodev2.h>
#include <sys/ioctl.h>
#include <errno.h>
#include <stddef.h>

struct native_range {
    unsigned pixel, width, height;
    struct v4l2_fract shortest, longest, step;
};
typedef void (*format_callback)(void *, const struct native_range *);

static int query(int fd, unsigned long request, void *data) {
    int result;
    do { result = ioctl(fd, request, data); } while (result == -1 && errno == EINTR);
    return result;
}

static void intervals(int fd, unsigned pixel, unsigned width, unsigned height,
                      void *ctx, format_callback found) {
    struct v4l2_frmivalenum interval = {
        .pixel_format = pixel, .width = width, .height = height
    };
    struct native_range range = {.pixel = pixel, .width = width, .height = height};
    for (; query(fd, VIDIOC_ENUM_FRAMEINTERVALS, &interval) == 0; ++interval.index) {
        if (interval.type == V4L2_FRMIVAL_TYPE_DISCRETE) {
            range.shortest = range.longest = interval.discrete;
            found(ctx, &range);
        } else {
            if (interval.type == V4L2_FRMIVAL_TYPE_STEPWISE ||
                interval.type == V4L2_FRMIVAL_TYPE_CONTINUOUS) {
                range.shortest = interval.stepwise.min;
                range.longest = interval.stepwise.max;
                if (interval.type == V4L2_FRMIVAL_TYPE_STEPWISE) {
                    range.step = interval.stepwise.step;
                    if (!range.step.numerator || !range.step.denominator) break;
                }
                found(ctx, &range);
            }
            break;
        }
    }
}

static int in_grid(unsigned value, unsigned min, unsigned max, unsigned step) {
    return value >= min && value <= max && step && (value - min) % step == 0;
}

static void sizes(int fd, unsigned pixel, unsigned want_w, unsigned want_h,
                  void *ctx, format_callback found) {
    struct v4l2_frmsizeenum size = { .pixel_format = pixel };
    for (; query(fd, VIDIOC_ENUM_FRAMESIZES, &size) == 0; ++size.index) {
        if (size.type == V4L2_FRMSIZE_TYPE_DISCRETE) {
            if (!want_w || (size.discrete.width == want_w && size.discrete.height == want_h))
                intervals(fd, pixel, size.discrete.width, size.discrete.height, ctx, found);
            continue;
        }
        if (size.type != V4L2_FRMSIZE_TYPE_CONTINUOUS && size.type != V4L2_FRMSIZE_TYPE_STEPWISE)
            break;

        // A continuous size space can contain millions of pairs. Present the advertised
        // endpoints plus common preview sizes on its grid, validating intervals per size.
        struct v4l2_frmsize_stepwise span = size.stepwise;
        unsigned candidates[][2] = {
            {span.min_width, span.min_height}, {span.max_width, span.max_height},
            {3840,2160}, {2160,3840}, {1920,1080}, {1080,1920}, {1280,720}, {720,1280},
            {1920,1440}, {1280,960}, {640,480}, {640,360}, {360,640}
        };
        unsigned dx = size.type == V4L2_FRMSIZE_TYPE_CONTINUOUS ? 1 : span.step_width;
        unsigned dy = size.type == V4L2_FRMSIZE_TYPE_CONTINUOUS ? 1 : span.step_height;
        if (want_w) {
            if (in_grid(want_w, span.min_width, span.max_width, dx) &&
                in_grid(want_h, span.min_height, span.max_height, dy))
                intervals(fd, pixel, want_w, want_h, ctx, found);
            break;
        }
        for (size_t i = 0; i < sizeof(candidates) / sizeof(candidates[0]); ++i) {
            unsigned w = candidates[i][0], h = candidates[i][1];
            if (in_grid(w, span.min_width, span.max_width, dx) &&
                in_grid(h, span.min_height, span.max_height, dy))
                intervals(fd, pixel, w, h, ctx, found);
        }
        break;
    }
}

void link_v4l2_formats(int fd, unsigned want_w, unsigned want_h, void *ctx, format_callback found) {
    // Match FFmpeg's single-planar VideoCapture input. These three ENUM queries
    // require neither a writable descriptor nor buffer allocation or streaming.
    struct v4l2_fmtdesc format = { .type = V4L2_BUF_TYPE_VIDEO_CAPTURE };
    for (; query(fd, VIDIOC_ENUM_FMT, &format) == 0; ++format.index)
        sizes(fd, format.pixelformat, want_w, want_h, ctx, found);
}
