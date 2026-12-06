#ifndef FERRISNAV_MOBILE_H
#define FERRISNAV_MOBILE_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* 初始化引擎（幂等）。返回 0。 */
int32_t fnav_init(void);

/* 释放引擎状态（进程退出前调用）。返回 0。 */
int32_t fnav_shutdown(void);

/* 加载 OBF：0=成功 1=路径为空 2=打开或路由索引解析失败 */
int32_t fnav_load_obf(const char *path);

/* 综合搜索（POI/地址/公交），返回 JSON 数组字符串；须 fnav_free。 */
char *fnav_search(const char *query, int32_t limit);

/* 规划路线：0=成功 1=未加载路网 2=规划失败 */
int32_t fnav_plan(double from_lat, double from_lon, double to_lat, double to_lon);

/* 定位推进：0=已推进 1=无路线。内部更新 NavState 并排队播报文案。 */
int32_t fnav_tick(double lat, double lon, double speed_mps);

/* 导航状态 JSON（has_route/to_next/remaining/eta/off_route/arrived 等）；须 fnav_free。 */
char *fnav_state_json(void);

/* 取下一条播报文案（宿主负责 TTS）；无播报返回 NULL；须 fnav_free。 */
char *fnav_poll_voice(void);

/* 释放以上所有返回的字符串。 */
void fnav_free(char *ptr);

#ifdef __cplusplus
}
#endif

#endif /* FERRISNAV_MOBILE_H */
