# Used only by the release build in GitHub Actions (.github/workflows/release.yml),
# through CMAKE_PROJECT_INCLUDE_BEFORE. Local builds don't load it, so they keep
# tuning whisper.cpp for the machine they're built on (GGML_NATIVE).
#
# A downloadable app runs on other Macs, so don't use the build machine's CPU:
#   Intel slice:         AVX2 + FMA + F16C (every Intel Mac from 2013 on, incl. the 2017 MacBook Air)
#   Apple silicon slice: ARMv8.2 with dot product + fp16 (every M-series chip)
set(GGML_NATIVE OFF CACHE BOOL "" FORCE)
if(CMAKE_OSX_ARCHITECTURES STREQUAL "x86_64")
  foreach(flag GGML_AVX GGML_AVX2 GGML_FMA GGML_F16C)
    set(${flag} ON CACHE BOOL "" FORCE)
  endforeach()
elseif(CMAKE_OSX_ARCHITECTURES STREQUAL "arm64")
  set(GGML_CPU_ARM_ARCH "armv8.2-a+dotprod+fp16" CACHE STRING "" FORCE)
endif()
